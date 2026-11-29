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
  for (const figure of document.querySelectorAll("figure.sketch")) {
    const visible = [...figure.querySelectorAll("svg[data-variant]")]
      .filter(svg => getComputedStyle(svg).display !== "none");
    if (visible.length !== 1 || visible[0].dataset.variant !== variant) {
      problems.push(figure.id + ": wrong visible variant");
      continue;
    }
    const svg = visible[0];
    const minimum = variant === "wide" ? 13 : 12;
    for (const text of svg.querySelectorAll("text")) {
      labels++;
      const message = figure.id + ": " + text.textContent;
      const box = text.closest("g.box")?.querySelector("rect");
      if (!box) {
        problems.push(message + " has no box");
        continue;
      }
      const bounds = text.getBBox();
      const frame = box.getBBox();
      const inset = 8;
      if (bounds.x < frame.x + inset || bounds.y < frame.y + inset ||
          bounds.x + bounds.width > frame.x + frame.width - inset ||
          bounds.y + bounds.height > frame.y + frame.height - inset) {
        problems.push(message + " crosses its padded box: " +
          JSON.stringify([bounds.x, bounds.y, bounds.width, bounds.height]));
      }
      if (text.classList.contains("body") || text.classList.contains("mono")) {
        if (text.querySelectorAll("tspan").length > 2) problems.push(message + " exceeds two body lines");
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
