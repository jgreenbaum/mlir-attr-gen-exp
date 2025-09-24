use std::fmt::Display;
use std::io::Error;

#[macro_export]
macro_rules! gen_error {
    ($msg:expr) => {
        GenError::Internal(InternalError::new($msg))
    };
}

#[derive(Debug)]
pub enum GenError {
    Internal(InternalError),
    Io(std::io::Error),
    TableGen(tblgen::Error),
    Other(Box<dyn std::error::Error>)
}

impl std::error::Error for GenError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        None
    }

    fn description(&self) -> &str {
        "description() is deprecated; use Display"
    }

    fn cause(&self) -> Option<&dyn std::error::Error> {
        match self {
            GenError::Internal(gen_error) => Some(gen_error),
            GenError::Io(error) => Some(error),
            GenError::TableGen(source_error) => Some(source_error),
            GenError::Other(_) => None,
                    }
    }

    // fn provide<'a>(&'a self, request: &mut std::error::Request<'a>) {}
}

impl Display for GenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            GenError::Internal(gen_error) => gen_error.fmt(f),
            GenError::Io(error) => error.fmt(f),
            GenError::TableGen(source_error) => source_error.fmt(f),
            GenError::Other(error) => error.fmt(f),
        }
    }
}

impl From<InternalError> for GenError {
    fn from(value: InternalError) -> Self {
        GenError::Internal(value)
    }
}

impl From<std::io::Error> for GenError {
    fn from(value: std::io::Error) -> Self {
        GenError::Io(value)
    }
}

impl From<tblgen::Error> for GenError {
    fn from(value: tblgen::Error) -> Self {
        GenError::TableGen(value)
    }
}

impl From<Box<dyn std::error::Error>> for GenError {
    fn from(value: Box<dyn std::error::Error>) -> Self {
        GenError::Other(value)
    }
}

/// Custom error type for the generator.
#[derive(Debug)]
pub struct InternalError {
    message: String,
}

impl InternalError {
    pub fn new(msg: String) -> Self {
        panic!("{}", msg);
        // GenError { message: msg }
    }
}

impl Display for InternalError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for InternalError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        None
    }

    fn description(&self) -> &str {
        "description() is deprecated; use Display"
    }

    fn cause(&self) -> Option<&dyn std::error::Error> {
        self.source()
    }
}

impl Into<std::io::Error> for InternalError {
    fn into(self) -> std::io::Error {
        Error::new(std::io::ErrorKind::Other, self)
    }
}