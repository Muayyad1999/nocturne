//! S31, a standing permission. Empty until that delivery is built: it writes here what its methods
//! are asked, and edits no other file of this test.

use super::{Asked, Net};

pub async fn walk(_: &Net, _: &[String]) -> Vec<Asked> {
    Vec::new()
}
