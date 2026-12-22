use std::fmt::Write;

use crate::support::TestRepo;

const SKEW: usize = 200;

pub fn generated_history(commits: usize, skewed: Option<usize>) -> TestRepo {
    let repo = TestRepo::new();
    let mut stream = String::new();
    let mut main = 0;
    let mut side = 0;
    for mark in 1..=commits {
        let step = mark % 10;
        let on_side = matches!(step, 3 | 5 | 7);
        let branch = if on_side { "side" } else { "main" };
        let topic = match mark {
            _ if mark % 33_333 == 0 => "needle",
            _ if mark % 20 == 0 => "parser",
            _ => "window",
        };
        let message = format!("change {mark} of the {topic}\n\nMore about change {mark}.\n");
        let author = mark % 25;
        let time = if skewed == Some(mark) {
            1_500_000_000 + (mark - SKEW) * 600
        } else {
            1_500_000_000 + mark * 600
        };
        write!(
            stream,
            "commit refs/heads/{branch}\nmark :{mark}\n\
             author Author {author} <author{author}@example.com> {time} +0000\n\
             committer Author {author} <author{author}@example.com> {time} +0000\n\
             data {}\n{message}",
            message.len()
        )
        .unwrap();
        let parent = if step == 3 || !on_side { main } else { side };
        if parent > 0 {
            writeln!(stream, "from :{parent}").unwrap();
        }
        if step == 9 {
            writeln!(stream, "merge :{side}").unwrap();
        }
        let content = format!("{mark}\n");
        write!(
            stream,
            "M 100644 inline folder{}/file{}.txt\ndata {}\n{content}\n",
            mark % 40,
            mark % 200,
            content.len()
        )
        .unwrap();
        if on_side {
            side = mark;
        } else {
            main = mark;
        }
    }
    if let Some(skewed) = skewed {
        writeln!(
            stream,
            "reset refs/heads/release\nfrom :{}\n",
            skewed - SKEW / 4
        )
        .unwrap();
    }
    repo.git_with_input(&["fast-import", "--quiet", "--force"], stream.as_bytes());
    repo
}
