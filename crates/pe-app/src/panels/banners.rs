//! The answers each banner offers (plan, Task 14, "`Unconfirmed` shows a
//! banner with the answers that fit the doubt"). A banner with answers
//! stops something (saving, a reload) until it is answered, so it cannot be
//! closed; one without answers is only news, and can.

use crate::photo_state::{Doubt, Resolution};
use crate::session::{Action, Banner};

/// One button on a banner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    KeepEdits,
    StartAgain,
    UseThem,
    Ignore,
    Reload,
    KeepMyChanges,
    DiscardThem,
    DiscardMyChanges,
    TryAgain,
    RetrySaves,
    RetryRebuild,
}

impl Answer {
    pub fn label(self) -> &'static str {
        match self {
            Answer::KeepEdits => "Keep edits",
            Answer::StartAgain => "Start again",
            Answer::UseThem => "Use them",
            Answer::Ignore => "Ignore",
            Answer::Reload => "Reload",
            Answer::KeepMyChanges => "Keep my changes",
            Answer::DiscardThem => "Discard them",
            Answer::DiscardMyChanges => "Discard my changes",
            Answer::TryAgain | Answer::RetrySaves | Answer::RetryRebuild => "Try again",
        }
    }

    /// What pressing it asks of the session.
    pub fn action(self) -> Action {
        match self {
            Answer::KeepEdits | Answer::KeepMyChanges => Action::Resolve(Resolution::KeepEdits),
            Answer::StartAgain => Action::Resolve(Resolution::StartAgain),
            Answer::UseThem => Action::Resolve(Resolution::UseOrphan),
            Answer::Ignore => Action::Resolve(Resolution::IgnoreOrphan),
            // Opening the scan again is also how an edits file that could
            // not be used, or changes held over a reload, are tried again.
            Answer::Reload | Answer::TryAgain => Action::Reload,
            Answer::DiscardThem | Answer::DiscardMyChanges => Action::DiscardUnsaved,
            Answer::RetrySaves => Action::RetryFailedSaves,
            Answer::RetryRebuild => Action::RetryRebuild,
        }
    }
}

/// The answers `banner` offers. `dirty`: the photo has changes that are not
/// saved, so a doubt also offers to throw them away.
pub fn answers(banner: &Banner, dirty: bool) -> Vec<Answer> {
    use Answer::*;
    let (mut answers, doubt) = match banner {
        Banner::Doubt(
            Doubt::FingerprintDiffers
            | Doubt::HashDiffers
            | Doubt::NoBaseline
            | Doubt::CouldNotCheck,
        ) => (vec![KeepEdits, StartAgain], true),
        Banner::Doubt(Doubt::EditsDamaged) => (vec![StartAgain], true),
        Banner::Doubt(Doubt::OrphanOffered) => (vec![UseThem, Ignore], true),
        Banner::Doubt(Doubt::SourceChangedSinceOpen) => (vec![Reload], true),
        Banner::Doubt(Doubt::CarriedOver) => (vec![KeepMyChanges, DiscardThem], true),
        Banner::ReadOnly(_) => (vec![TryAgain], true),
        Banner::CarriedHeld(_) => (vec![TryAgain, DiscardThem], false),
        Banner::SaveFailed => (vec![RetrySaves], false),
        Banner::RebuildFailed(_) => (vec![RetryRebuild], false),
        Banner::RecoveredFromBackup
        | Banner::OtherEditsIgnored
        | Banner::SavedInFallback
        | Banner::LoadFailed(_)
        | Banner::ProfileRefused(_)
        | Banner::StoredProfileUnusable => (Vec::new(), false),
    };
    // A way out that needs nothing from the disk.
    if doubt && dirty && !answers.contains(&DiscardThem) {
        answers.push(DiscardMyChanges);
    }
    answers
}

/// Whether `banner` may be closed without being answered.
pub fn closable(banner: &Banner) -> bool {
    answers(banner, false).is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;
    use Answer::*;

    fn doubt(d: Doubt) -> Banner {
        Banner::Doubt(d)
    }

    #[test]
    fn each_doubt_offers_the_answers_that_fit_it() {
        for d in [
            Doubt::FingerprintDiffers,
            Doubt::HashDiffers,
            Doubt::NoBaseline,
            Doubt::CouldNotCheck,
        ] {
            assert_eq!(answers(&doubt(d), false), [KeepEdits, StartAgain], "{d:?}");
        }
        assert_eq!(answers(&doubt(Doubt::EditsDamaged), false), [StartAgain]);
        assert_eq!(
            answers(&doubt(Doubt::OrphanOffered), false),
            [UseThem, Ignore]
        );
        assert_eq!(
            answers(&doubt(Doubt::SourceChangedSinceOpen), false),
            [Reload]
        );
        assert_eq!(
            answers(&doubt(Doubt::CarriedOver), false),
            [KeepMyChanges, DiscardThem]
        );
    }

    #[test]
    fn a_doubt_over_unsaved_changes_also_offers_to_discard_them() {
        assert_eq!(
            answers(&doubt(Doubt::NoBaseline), true),
            [KeepEdits, StartAgain, DiscardMyChanges]
        );
        assert_eq!(
            answers(&doubt(Doubt::SourceChangedSinceOpen), true),
            [Reload, DiscardMyChanges]
        );
        // It already has one.
        assert_eq!(
            answers(&doubt(Doubt::CarriedOver), true),
            [KeepMyChanges, DiscardThem]
        );
        assert_eq!(
            answers(&Banner::ReadOnly("locked".into()), true),
            [TryAgain, DiscardMyChanges]
        );
    }

    #[test]
    fn failures_offer_to_try_again() {
        assert_eq!(
            answers(&Banner::ReadOnly("locked".into()), false),
            [TryAgain]
        );
        assert_eq!(answers(&Banner::SaveFailed, false), [RetrySaves]);
        assert_eq!(
            answers(&Banner::RebuildFailed("no memory".into()), false),
            [RetryRebuild]
        );
        assert_eq!(
            answers(&Banner::CarriedHeld("held".into()), true),
            [TryAgain, DiscardThem]
        );
    }

    #[test]
    fn news_can_be_closed_and_decisions_cannot() {
        for news in [
            Banner::RecoveredFromBackup,
            Banner::OtherEditsIgnored,
            Banner::SavedInFallback,
            Banner::LoadFailed("gone".into()),
            Banner::ProfileRefused("wrong kind".into()),
            Banner::StoredProfileUnusable,
        ] {
            assert!(answers(&news, true).is_empty(), "{news:?}");
            assert!(closable(&news), "{news:?}");
        }
        for decision in [
            doubt(Doubt::OrphanOffered),
            Banner::SaveFailed,
            Banner::CarriedHeld("held".into()),
            Banner::ReadOnly("locked".into()),
        ] {
            assert!(!closable(&decision), "{decision:?}");
        }
    }

    #[test]
    fn every_answer_has_a_label_and_an_action() {
        let all = [
            KeepEdits,
            StartAgain,
            UseThem,
            Ignore,
            Reload,
            KeepMyChanges,
            DiscardThem,
            DiscardMyChanges,
            TryAgain,
            RetrySaves,
            RetryRebuild,
        ];
        for answer in all {
            assert!(!answer.label().is_empty(), "{answer:?}");
        }
        let resolves =
            |a: Answer, r: Resolution| matches!(a.action(), Action::Resolve(got) if got == r);
        assert!(resolves(KeepEdits, Resolution::KeepEdits));
        assert!(resolves(KeepMyChanges, Resolution::KeepEdits));
        assert!(resolves(StartAgain, Resolution::StartAgain));
        assert!(resolves(UseThem, Resolution::UseOrphan));
        assert!(resolves(Ignore, Resolution::IgnoreOrphan));
        assert!(matches!(DiscardThem.action(), Action::DiscardUnsaved));
        assert!(matches!(DiscardMyChanges.action(), Action::DiscardUnsaved));
        assert!(matches!(Reload.action(), Action::Reload));
        assert!(matches!(TryAgain.action(), Action::Reload));
        assert!(matches!(RetrySaves.action(), Action::RetryFailedSaves));
        assert!(matches!(RetryRebuild.action(), Action::RetryRebuild));
    }
}
