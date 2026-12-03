use crate::db::Result;
use serde_json::Value;

pub(crate) const UNAVAILABLE: &str = "The Orka desktop connector is unavailable on this platform.";

pub(crate) fn exchange(_request: &Value) -> Result<Value> {
    Err(UNAVAILABLE.into())
}
