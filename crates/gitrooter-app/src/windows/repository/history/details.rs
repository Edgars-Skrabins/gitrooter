use gitrooter_git::{ChangeKind, ChangedFile, CommitDetails, GraphRow};
use slint::{ModelRc, VecModel};

use crate::initials::initials;
use crate::windows::repository::history::dates::absolute_date;
use crate::windows::repository::history::rows::{history_ref, visible_refs};
use crate::{DiffViewFile, DiffViewFileStatus, HistoryCommit, HistoryParent, HistoryRef};

pub fn commit_view(
    details: &CommitDetails,
    row: Option<&GraphRow>,
    show_remotes: bool,
) -> HistoryCommit {
    let (subject, body) = split_message(&details.message);
    let refs: Vec<HistoryRef> = row
        .map(|row| {
            visible_refs(row, show_remotes)
                .into_iter()
                .map(history_ref)
                .collect()
        })
        .unwrap_or_default();
    let parents: Vec<HistoryParent> = details
        .parents
        .iter()
        .map(|parent| HistoryParent {
            id: parent.as_str().into(),
            short_id: parent.short().into(),
        })
        .collect();
    let author = &details.author;
    let committer = &details.committer;
    HistoryCommit {
        id: details.id.as_str().into(),
        short_id: details.id.short().into(),
        subject: subject.into(),
        body: body.into(),
        author: author.name.as_str().into(),
        author_email: author.email.as_str().into(),
        author_date: absolute_date(author.time).into(),
        initials: initials(&author.name, &author.email).into(),
        committer: committer.name.as_str().into(),
        committer_email: committer.email.as_str().into(),
        committer_date: absolute_date(committer.time).into(),
        show_committer: committer.name != author.name
            || committer.email != author.email
            || committer.time != author.time,
        parents: ModelRc::new(VecModel::from(parents)),
        refs: ModelRc::new(VecModel::from(refs)),
        colour: row.map_or(0, |row| i32::try_from(row.colour).unwrap_or_default()),
    }
}

pub fn split_message(message: &str) -> (String, String) {
    let message = message.trim();
    match message.split_once('\n') {
        Some((subject, body)) => (subject.trim().to_owned(), body.trim().to_owned()),
        None => (message.to_owned(), String::new()),
    }
}

pub fn file_view(file: &ChangedFile) -> DiffViewFile {
    let (directory, name) = match file.path.rsplit_once('/') {
        Some((directory, name)) => (directory, name),
        None => ("", file.path.as_str()),
    };
    DiffViewFile {
        path: file.path.as_str().into(),
        name: name.into(),
        directory: directory.into(),
        status: file_status(file.status),
        additions: i32::try_from(file.additions).unwrap_or(i32::MAX),
        deletions: i32::try_from(file.deletions).unwrap_or(i32::MAX),
        binary: file.is_binary,
        collapsed: false,
        row: 0,
    }
}

fn file_status(status: ChangeKind) -> DiffViewFileStatus {
    match status {
        ChangeKind::Added => DiffViewFileStatus::Added,
        ChangeKind::Modified => DiffViewFileStatus::Modified,
        ChangeKind::Deleted => DiffViewFileStatus::Deleted,
        ChangeKind::Renamed => DiffViewFileStatus::Renamed,
        ChangeKind::Copied => DiffViewFileStatus::Copied,
        ChangeKind::TypeChanged => DiffViewFileStatus::TypeChanged,
        ChangeKind::Unmerged => DiffViewFileStatus::Unmerged,
    }
}

#[cfg(test)]
mod tests {
    use gitrooter_git::{CommitId, Signature, Timestamp};
    use slint::Model;

    use super::*;

    fn signature(name: &str, seconds: i64) -> Signature {
        Signature {
            name: name.to_owned(),
            email: format!("{}@example.com", name.to_lowercase()),
            time: Timestamp {
                seconds,
                offset_seconds: 0,
            },
        }
    }

    #[test]
    fn messages_split_into_subject_and_body() {
        assert_eq!(
            split_message("Fix parser\n\nHandles empty input.\nAnd tabs.\n"),
            (
                "Fix parser".to_owned(),
                "Handles empty input.\nAnd tabs.".to_owned()
            )
        );
        assert_eq!(
            split_message("One line"),
            ("One line".to_owned(), String::new())
        );
    }

    #[test]
    fn details_show_the_committer_only_when_it_differs() {
        let id: CommitId = "1".repeat(40).parse().unwrap();
        let parent: CommitId = "2".repeat(40).parse().unwrap();
        let mut details = CommitDetails {
            id,
            message: "Subject\n\nBody".to_owned(),
            author: signature("Ada", 0),
            committer: signature("Ada", 0),
            parents: vec![parent],
            files: Vec::new(),
        };
        let view = commit_view(&details, None, true);
        assert_eq!(view.subject.as_str(), "Subject");
        assert_eq!(view.body.as_str(), "Body");
        assert_eq!(view.author_email.as_str(), "ada@example.com");
        assert_eq!(view.author_date.as_str(), "1970-01-01 00:00 +0000");
        assert_eq!(view.initials.as_str(), "A");
        assert!(!view.show_committer);
        assert_eq!(view.parents.row_count(), 1);
        assert_eq!(
            view.parents.row_data(0).unwrap().short_id.as_str(),
            "2222222"
        );
        details.committer = signature("Bot", 60);
        assert!(commit_view(&details, None, true).show_committer);
    }

    #[test]
    fn changed_files_split_into_name_and_directory() {
        let file = ChangedFile {
            path: "src/app/main.rs".to_owned(),
            old_path: None,
            status: ChangeKind::Renamed,
            is_binary: false,
            additions: 4,
            deletions: 1,
        };
        let view = file_view(&file);
        assert_eq!(view.name.as_str(), "main.rs");
        assert_eq!(view.directory.as_str(), "src/app");
        assert_eq!(view.status, DiffViewFileStatus::Renamed);
        assert_eq!(view.additions, 4);
        let root = file_view(&ChangedFile {
            path: "README.md".to_owned(),
            ..file
        });
        assert_eq!(root.directory.as_str(), "");
        assert_eq!(root.name.as_str(), "README.md");
    }
}
