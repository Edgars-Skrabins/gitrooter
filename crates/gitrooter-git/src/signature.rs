use crate::text::lossy;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Timestamp {
    pub seconds: i64,
    pub offset_seconds: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Signature {
    pub name: String,
    pub email: String,
    pub time: Timestamp,
}

impl Timestamp {
    pub(crate) fn from_signature(signature: &gix::actor::SignatureRef<'_>) -> Timestamp {
        let offset_seconds = signature.time().map(|time| time.offset).unwrap_or(0);
        Timestamp {
            seconds: signature.seconds(),
            offset_seconds,
        }
    }
}

impl Signature {
    pub(crate) fn from_ref(signature: &gix::actor::SignatureRef<'_>) -> Signature {
        let trimmed = signature.trim();
        Signature {
            name: lossy(trimmed.name),
            email: lossy(trimmed.email),
            time: Timestamp::from_signature(signature),
        }
    }
}
