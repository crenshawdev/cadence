// risk.rs - what a risk check needs on its own: like a review, it belongs to one owner
use crate::Refusal;
use crate::review::check_owners;
use crate::store::Ctx;

pub fn check(ctx: &Ctx) -> Result<(), Refusal> {
    check_owners(ctx, "risk-check")
}
