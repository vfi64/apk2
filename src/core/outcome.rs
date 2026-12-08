use std::io;

pub enum State {
    Pass,
    Rejected,
    Error,
    Blocked,
}

pub struct Failure {
    pub state: State,
    pub message: String,
}

impl Failure {
    pub fn blocked(message: impl Into<String>) -> Self {
        Self {
            state: State::Blocked,
            message: message.into(),
        }
    }
}

impl From<io::Error> for Failure {
    fn from(error: io::Error) -> Self {
        Self {
            state: State::Error,
            message: error.to_string(),
        }
    }
}
