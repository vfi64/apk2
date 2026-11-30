#!/usr/bin/env python3
"""Check the website sketches in Chrome and optionally save review artifacts."""

import argparse
from base64 import b64decode
import json
import os
from pathlib import Path
import select
import shutil
import subprocess
import tempfile
import time


ROOT = Path(__file__).resolve().parents[1]
FIGURES = ("s1", "s2", "s3", "s4-working-tree", "s4-apk2", "s5", "s6")
MAC_CHROME = Path("/Applications/Google Chrome.app/Contents/MacOS/Google Chrome")
CHECK_LAYOUT = r"""
(variant => {
  const problems = [];
  const figures = [];
  let labels = 0;
  const root = document.documentElement;
  if (root.scrollWidth > root.clientWidth) problems.push("document overflows viewport");
  function contains(outer, inner, inset = 0) {
    return inner.x >= outer.x + inset && inner.y >= outer.y + inset &&
      inner.x + inner.width <= outer.x + outer.width - inset &&
      inner.y + inner.height <= outer.y + outer.height - inset;
  }
  function overlaps(a, b) {
    return a.x < b.x + b.width && b.x < a.x + a.width &&
      a.y < b.y + b.height && b.y < a.y + a.height;
  }
  function pathSegments(path) {
    // Diagram edges use one absolute move followed by horizontal and vertical segments.
    const [move, ...commands] = path.getAttribute("d").trim().split(/(?=[A-Za-z])/);
    let [x, y] = move.slice(1).trim().split(/[ ,]+/).map(Number);
    if (!move.startsWith("M") || !Number.isFinite(x) || !Number.isFinite(y)) {
      throw new Error("Invalid edge start: " + move);
    }
    return commands.map(command => {
      const coordinate = Number(command.slice(1).trim());
      if (!/^[HV]/.test(command) || !Number.isFinite(coordinate)) {
        throw new Error("Unsupported edge segment: " + command);
      }
      const nextX = command[0] === "H" ? coordinate : x;
      const nextY = command[0] === "V" ? coordinate : y;
      const segment = [Math.min(x, nextX), Math.min(y, nextY),
                       Math.max(x, nextX), Math.max(y, nextY)];
      x = nextX;
      y = nextY;
      return segment;
    });
  }
  function intersectsLabel([left, top, right, bottom], label, margin) {
    return right >= label.x - margin && left <= label.x + label.width + margin &&
      bottom >= label.y - margin && top <= label.y + label.height + margin;
  }
  function onBorder(point, rect) {
    const inX = point.x >= rect.x && point.x <= rect.x + rect.width;
    const inY = point.y >= rect.y && point.y <= rect.y + rect.height;
    const near = (a, b) => Math.abs(a - b) < 0.5;
    return (inX && (near(point.y, rect.y) || near(point.y, rect.y + rect.height))) ||
      (inY && (near(point.x, rect.x) || near(point.x, rect.x + rect.width)));
  }
  for (const figure of document.querySelectorAll("figure.sketch")) {
    const visible = [...figure.querySelectorAll("svg[data-variant]")]
      .filter(svg => getComputedStyle(svg).display !== "none");
    if (visible.length !== 1 || visible[0].dataset.variant !== variant) {
      problems.push(figure.id + ": wrong visible variant");
      continue;
    }
    const svg = visible[0];
    const minimum = variant === "wide" ? 13 : 12;
    const boxes = [...svg.querySelectorAll("g.box > rect")];
    const texts = [...svg.querySelectorAll("text")];
    for (const box of boxes) {
      for (let group = box.parentElement.parentElement; group !== svg; group = group.parentElement) {
        if (!group.matches("g.frame")) continue;
        const frame = group.querySelector(":scope > rect");
        if (!frame || !contains(frame.getBBox(), box.getBBox())) {
          problems.push(figure.id + ": box outside frame: " +
            box.parentElement.querySelector("text").textContent);
        }
      }
    }
    const nodes = new Map([...svg.querySelectorAll("g[data-node]")].map(group =>
      [group.dataset.node, group.querySelector(":scope > rect").getBBox()]));
    const edgeSegments = new Map();
    for (const edge of svg.querySelectorAll("g.edge")) {
      const path = edge.querySelector("path");
      edgeSegments.set(edge, pathSegments(path));
      const source = nodes.get(edge.dataset.from);
      const target = nodes.get(edge.dataset.to);
      if (!source || !target || !onBorder(path.getPointAtLength(0), source) ||
          !onBorder(path.getPointAtLength(path.getTotalLength()), target)) {
        problems.push(figure.id + ": arrow misses " + edge.dataset.from + " → " + edge.dataset.to);
      }
    }
    const svgScale = svg.getScreenCTM();
    const margin = 2 / Math.hypot(svgScale.a, svgScale.b);
    const textBounds = new Map(texts.map(text => [text, text.getBBox()]));
    for (const text of texts) {
      labels++;
      const message = figure.id + ": " + text.textContent;
      const bounds = textBounds.get(text);
      if (text.classList.contains("edge-label")) {
        if (!contains(svg.viewBox.baseVal, bounds)) problems.push(message + " crosses SVG border");
        if (boxes.some(box => overlaps(bounds, box.getBBox()))) {
          problems.push(message + " overlaps a box");
        }
        if (texts.some(other => other !== text && overlaps(bounds, textBounds.get(other)))) {
          problems.push(message + " overlaps a label");
        }
        const ownEdge = text.closest("g.edge");
        for (const [edge, segments] of edgeSegments) {
          if (edge !== ownEdge && segments.some(segment => intersectsLabel(segment, bounds, margin))) {
            problems.push(message + " within 2 CSS px of edge " +
              edge.dataset.from + " → " + edge.dataset.to);
          }
        }
      } else {
        const box = text.closest("g.box")?.querySelector("rect");
        if (!box) {
          problems.push(message + " has no box");
        } else if (!contains(box.getBBox(), bounds, 8)) {
          problems.push(message + " crosses its padded box: " +
            JSON.stringify([bounds.x, bounds.y, bounds.width, bounds.height]));
        }
        if (text.classList.contains("body") || text.classList.contains("mono")) {
          if (text.querySelectorAll("tspan").length > 2) problems.push(message + " exceeds two body lines");
        }
      }
      const ctm = text.getScreenCTM();
      const size = parseFloat(getComputedStyle(text).fontSize) * Math.hypot(ctm.a, ctm.b);
      if (size < minimum) problems.push(message + " below " + minimum + " CSS px");
    }
    const rect = figure.getBoundingClientRect();
    figures.push({id: figure.id, x: 0, y: Math.floor(rect.top + window.scrollY),
                  width: root.clientWidth, height: Math.ceil(rect.height + 1), scale: 1});
  }
  return {problems, figures, labels, width: root.clientWidth};
})
"""


class Chrome:
    """Exchange DevTools JSON with Chrome using its null-delimited pipe."""

    def __init__(self, executable, profile):
        self.process = subprocess.Popen(
            ["/bin/sh", "-c", 'exec "$@" 3<&0 4>&1', "chrome", executable,
             "--headless", "--disable-gpu", "--no-first-run", "--disable-dev-shm-usage",
             "--hide-scrollbars",
             "--remote-debugging-pipe", f"--user-data-dir={profile}", "about:blank"],
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
        )
        self.message_id = 0
        self.pending = b""
        self.session = None

    def call(self, method, **params):
        self.message_id += 1
        message = {"id": self.message_id, "method": method, "params": params}
        if self.session:
            message["sessionId"] = self.session
        self.process.stdin.write(json.dumps(message).encode() + b"\0")
        self.process.stdin.flush()
        deadline = time.monotonic() + 30
        while time.monotonic() < deadline:
            while b"\0" in self.pending:
                raw, self.pending = self.pending.split(b"\0", 1)
                reply = json.loads(raw)
                if reply.get("id") == self.message_id:
                    if "error" in reply:
                        raise RuntimeError(f"{method}: {reply['error']}")
                    return reply["result"]
            remaining = max(0, deadline - time.monotonic())
            if not select.select([self.process.stdout], [], [], remaining)[0]:
                break
            chunk = os.read(self.process.stdout.fileno(), 65536)
            if not chunk:
                raise RuntimeError(f"Chrome stopped while running {method}")
            self.pending += chunk
        raise TimeoutError(f"Chrome did not answer {method}")

    def evaluate(self, expression):
        response = self.call("Runtime.evaluate", expression=expression, returnByValue=True)
        if "exceptionDetails" in response:
            raise RuntimeError(response["exceptionDetails"])
        return response["result"].get("value")

    def open(self, path):
        target = self.call("Target.createTarget", url="about:blank")
        self.session = self.call(
            "Target.attachToTarget", targetId=target["targetId"], flatten=True
        )["sessionId"]
        self.call("Page.navigate", url=path.as_uri())
        for _ in range(100):
            if self.evaluate(
                'document.readyState === "complete" && document.styleSheets.length === 1'
            ):
                return
            time.sleep(.05)
        raise RuntimeError("Website or stylesheet failed to load")

    def close(self):
        self.session = None
        try:
            self.call("Browser.close")
        except (BrokenPipeError, RuntimeError, TimeoutError):
            if self.process.poll() is None:
                self.process.terminate()
        try:
            self.process.wait(timeout=5)
        except subprocess.TimeoutExpired:
            self.process.kill()
            self.process.wait()
        finally:
            self.process.stdin.close()
            self.process.stdout.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--chrome", help="Chrome or Chromium executable")
    parser.add_argument("--artifacts", type=Path, help="Directory for PNG images and A4 PDF")
    settings = parser.parse_args()
    executable = settings.chrome or next(
        (path for name in ("google-chrome", "google-chrome-stable", "chromium", "chromium-browser")
         if (path := shutil.which(name))),
        str(MAC_CHROME) if MAC_CHROME.is_file() else None,
    )
    if not executable:
        parser.error("Chrome or Chromium is required")
    if settings.artifacts:
        settings.artifacts.mkdir(parents=True, exist_ok=True)

    with tempfile.TemporaryDirectory(prefix="apk2-sketches-") as profile:
        browser = Chrome(executable, profile)
        try:
            browser.open(ROOT / "docs" / "index.html")
            for variant, width in (("wide", 1280), ("narrow", 390)):
                browser.call("Emulation.setDeviceMetricsOverride", width=width, height=960,
                             deviceScaleFactor=1, mobile=False)
                result = browser.evaluate(f"{CHECK_LAYOUT}({json.dumps(variant)})")
                found = tuple(figure["id"] for figure in result["figures"])
                if result["width"] != width:
                    result["problems"].append(f"Expected {width} CSS px, got {result['width']}")
                if found != FIGURES:
                    result["problems"].append(f"Unexpected figure order: {found}")
                if result["problems"]:
                    raise SystemExit("\n".join(f"{variant}: {issue}" for issue in result["problems"]))
                print(f"{width} px: {len(found)} sketches, {result['labels']} labels fit")
                if settings.artifacts:
                    for figure in result["figures"]:
                        name = figure.pop("id")
                        image = browser.call(
                            "Page.captureScreenshot", format="png", clip=figure,
                            captureBeyondViewport=True,
                        )
                        (settings.artifacts / f"{width}-{name}.png").write_bytes(b64decode(image["data"]))
            browser.call("Emulation.setEmulatedMedia", media="print")
            printed = browser.evaluate("""
              [...document.querySelectorAll('figure.sketch')].every(figure =>
                getComputedStyle(figure).breakInside === 'avoid' &&
                getComputedStyle(figure.querySelector('[data-variant="wide"]')).display !== 'none' &&
                getComputedStyle(figure.querySelector('[data-variant="narrow"]')).display === 'none')
            """)
            if not printed:
                raise SystemExit("Print must show wide sketches and avoid figure breaks")
            print("Print: wide variants, no figure breaks requested")
            if settings.artifacts:
                pdf = browser.call("Page.printToPDF", preferCSSPageSize=True,
                                   printBackground=True, displayHeaderFooter=False)
                (settings.artifacts / "apk2-a4.pdf").write_bytes(b64decode(pdf["data"]))
        finally:
            browser.close()


if __name__ == "__main__":
    main()
