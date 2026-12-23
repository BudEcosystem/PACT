//! Prefix reuse read off the deployment (docs/101 §5.2, test 14). The
//! reading is the checker's own
//! ([`pact_loader::serving::exposure::prefix_reuse`]), so the rule that a
//! measurement claims no more than the deployment bears out and the
//! publisher read one function.

use pact_loader::serving::exposure;
use pact_loader::serving::resolved::ResolvedDeployment;

use super::PrefixReuse;

/// What `rd` guarantees of prefix reuse, and why.
pub fn prefix_reuse(rd: &ResolvedDeployment) -> (PrefixReuse, String) {
    let (word, why) = exposure::prefix_reuse(rd);
    let reuse = PrefixReuse::ALL
        .into_iter()
        .find(|r| r.word() == word)
        .unwrap_or(PrefixReuse::None);
    (reuse, why)
}
