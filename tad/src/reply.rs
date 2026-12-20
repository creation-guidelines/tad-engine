//! What a run says, as one value: the text for stdout and for stderr in the order it is said, and the
//! exit code. A command returns it; `main` prints it once (functional core, imperative shell).
use std::process::ExitCode;

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Reply {
    said: Vec<Said>,
    code: u8,
}

/// A piece of text and the stream it goes to; kept in order, so that a person reading both streams on one
/// terminal sees what the run said as it said it.
#[derive(Debug, PartialEq, Eq)]
enum Said {
    Stdout(String),
    Stderr(String),
}

impl Reply {
    /// Said on stdout: what a parser reads.
    pub fn stdout(mut self, text: impl Into<String>) -> Reply {
        self.said.push(Said::Stdout(text.into()));
        self
    }

    /// Said on stderr: what is for the person.
    pub fn stderr(mut self, text: impl Into<String>) -> Reply {
        self.said.push(Said::Stderr(text.into()));
        self
    }

    /// Ends with this exit code (0 is done, 1 the data or the statement was refused, 2 the invocation is wrong).
    pub fn exiting(mut self, code: u8) -> Reply {
        self.code = code;
        self
    }

    /// Ends with the error, as `tad: ERROR` on stderr and exit code 1.
    pub fn failed(self, error: &anyhow::Error) -> Reply {
        self.stderr(format!("tad: {error:#}\n")).exiting(1)
    }

    /// What `earlier` said comes first; the exit code is this one's.
    pub fn after(self, earlier: Reply) -> Reply {
        let mut said = earlier.said;
        said.extend(self.said);
        Reply {
            said,
            code: self.code,
        }
    }

    /// Prints it, each text on its stream, in order.
    pub fn say(&self) {
        for said in &self.said {
            match said {
                Said::Stdout(text) => print!("{text}"),
                Said::Stderr(text) => eprint!("{text}"),
            }
        }
    }

    pub fn code(&self) -> ExitCode {
        ExitCode::from(self.code)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failure_follows_what_was_said_before_it_and_ends_with_one() {
        let reply = Reply::default()
            .stdout("rows\n")
            .failed(&anyhow::anyhow!("no engine"));
        assert_eq!(
            reply,
            Reply {
                said: vec![
                    Said::Stdout("rows\n".into()),
                    Said::Stderr("tad: no engine\n".into())
                ],
                code: 1
            }
        );
    }

    #[test]
    fn what_came_earlier_is_said_first_and_the_code_is_the_later_ones() {
        let later = Reply::default().stdout("b").exiting(2);
        let earlier = Reply::default().stderr("a").exiting(1);
        assert_eq!(
            later.after(earlier),
            Reply {
                said: vec![Said::Stderr("a".into()), Said::Stdout("b".into())],
                code: 2
            }
        );
    }
}
