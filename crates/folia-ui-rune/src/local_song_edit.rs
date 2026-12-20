//! Port of upstream `components/app/local-song-edit/localSongEdit.ts` — the pure
//! decision kernels of the playing-local-song metadata edit feature. Store/event
//! wiring (zustand, window events, db reads) is host integration; the rules below
//! decide everything those wires carry.

/// `getEditableLocalSongId` verbatim: the library id only when the song is a local
/// playback song; a song marked local without a localRef gives no id instead of
/// throwing. Inputs are the two facts the guard reads.
pub fn editable_local_song_id(is_local_playback_song: bool, local_ref_song_id: Option<&str>) -> Option<String> {
    if is_local_playback_song { local_ref_song_id.map(str::to_owned) } else { None }
}

/// `canRestoreLocalSong` verbatim: the stored answer counts only when it is for
/// this very song — another song's answer or an unread one offers nothing.
pub fn can_restore_local_song(store_song_id: Option<&str>, store_can_restore: Option<bool>, song_id: &str) -> bool {
    store_song_id == Some(song_id) && store_can_restore == Some(true)
}

/// The `checkCurrentLocalSongRestorable` race discipline as a manual-token machine:
/// every begun check takes the next token; only the latest token may write its
/// answer, and beginning a check for another song drops the old answer at once
/// (nothing offered until the new song's own answer arrives).
#[derive(Debug, Clone, Default)]
pub struct RestorableCheck {
    pub song_id: Option<String>,
    pub can_restore: Option<bool>,
    checks_begun: u64,
}

impl RestorableCheck {
    /// Begin a check for the playing song; returns the token the async read must
    /// present when it completes. Mirrors upstream: a different song resets the
    /// stored answer to null immediately.
    pub fn begin(&mut self, playing_song_id: Option<String>) -> u64 {
        self.checks_begun += 1;
        if self.song_id != playing_song_id {
            self.song_id = playing_song_id;
            self.can_restore = None;
        }
        self.checks_begun
    }

    /// `if (check === restorableChecksBegun)` — a superseded read writes nothing.
    pub fn complete(&mut self, token: u64, can_restore: bool) -> bool {
        if token == self.checks_begun {
            self.can_restore = Some(can_restore);
            true
        } else {
            false
        }
    }

    /// Whether the store currently offers a restore for this song.
    pub fn can_restore(&self, song_id: &str) -> bool {
        can_restore_local_song(self.song_id.as_deref(), self.can_restore, song_id)
    }
}

/// `restoreLocalSongToFileMetadata`'s outcome decision, IO injected: given whether
/// the record reads restorable and how many songs the restore changed, what the
/// feature reports. Upstream writes nothing when there is nothing to do — the
/// restore would also drop the song from the background fill queue for no reason.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RestoreOutcome {
    /// Not restorable or restore changed nothing: info message, no write.
    Nothing,
    /// Changed songs: success message + LOCAL_SONGS_PATCHED notification.
    Restored,
    /// The read or restore threw: error message.
    Failed,
}

pub fn decide_restore_outcome(read_and_restore: Result<usize, ()>) -> (RestoreOutcome, &'static str) {
    match read_and_restore {
        Ok(0) => (RestoreOutcome::Nothing, "localMusic.restoreToFileMetadataNothing"),
        Ok(_) => (RestoreOutcome::Restored, "localMusic.restoreToFileMetadataDone"),
        Err(()) => (RestoreOutcome::Failed, "localMusic.restoreToFileMetadataFailed"),
    }
}
