use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use gitrooter_github::{
    Error, GitHubClient, PullRequest, PullRequestFilter, PullRequestPage, RepositoryName, Result,
};
use slint::ComponentHandle;

use crate::PullRequestScope;
use crate::requests::Requests;
use crate::tasks::spawn_ui_future;
use crate::windows::repository::pull_requests::PullRequestsView;

const MOST_BRANCHES: usize = 100;
const MOST_COMPARED: usize = 500;

#[derive(Default)]
pub struct Listing {
    pull_requests: RefCell<Vec<Rc<PullRequest>>>,
    total: Cell<usize>,
    pages: Cell<usize>,
    next: RefCell<Option<String>>,
    loaded: Cell<bool>,
    loading: Cell<bool>,
    loading_more: Cell<bool>,
    error: RefCell<String>,
    requests: Requests,
}

impl Listing {
    pub fn pull_requests(&self) -> Vec<Rc<PullRequest>> {
        self.pull_requests.borrow().clone()
    }

    pub fn total(&self) -> usize {
        self.total.get()
    }

    pub fn has_more(&self) -> bool {
        self.next.borrow().is_some()
    }

    pub fn is_loaded(&self) -> bool {
        self.loaded.get()
    }

    pub fn is_loading(&self) -> bool {
        self.loading.get()
    }

    pub fn is_loading_more(&self) -> bool {
        self.loading_more.get()
    }

    pub fn error(&self) -> String {
        self.error.borrow().clone()
    }

    pub fn clear(&self) {
        self.requests.outdate();
        self.pull_requests.borrow_mut().clear();
        self.total.set(0);
        self.pages.set(0);
        *self.next.borrow_mut() = None;
        self.loaded.set(false);
        self.loading.set(false);
        self.loading_more.set(false);
        self.error.borrow_mut().clear();
    }

    pub fn replace(&self, updated: &PullRequest) {
        for pull_request in self.pull_requests.borrow_mut().iter_mut() {
            if pull_request.number == updated.number {
                *pull_request = Rc::new(updated.clone());
            }
        }
    }

    fn arrived(&self, page: PullRequestPage, pages: usize) {
        let more = self.loading_more.get();
        self.settle();
        self.loaded.set(true);
        self.total.set(page.total);
        *self.next.borrow_mut() = page.next;
        let arrived = page.pull_requests.into_iter().map(Rc::new);
        let mut known = self.pull_requests.borrow_mut();
        if more {
            self.pages.set(self.pages.get() + pages);
            let new: Vec<Rc<PullRequest>> = arrived
                .filter(|new| known.iter().all(|old| old.number != new.number))
                .collect();
            known.extend(new);
        } else {
            self.pages.set(pages);
            *known = arrived.collect();
        }
    }

    fn failed(&self, error: &Error) {
        self.settle();
        *self.error.borrow_mut() = error.to_string();
    }

    fn settle(&self) {
        self.loading.set(false);
        self.loading_more.set(false);
        self.error.borrow_mut().clear();
    }
}

impl PullRequestsView {
    pub(super) fn refresh(&self) {
        if self.remote().is_some() {
            self.refreshed_at.set(Some(std::time::Instant::now()));
            self.load(PullRequestScope::Open);
            self.load(PullRequestScope::Local);
            if self.closed.is_loaded() || self.scope.get() == PullRequestScope::Closed {
                self.load(PullRequestScope::Closed);
            }
            self.load_details();
        }
        self.render();
    }

    pub(super) fn load(&self, scope: PullRequestScope) {
        let Some(remote) = self.remote() else {
            return;
        };
        let listing = self.listing(scope);
        listing.loading.set(true);
        listing.loading_more.set(false);
        let repository = remote.repository;
        match filter_of(scope) {
            Some(filter) => {
                let pages = listing.pages.get().max(1);
                self.load_pages(scope, repository, filter, pages, None);
            }
            None => {
                let mut names: Vec<String> = Vec::new();
                for published in self
                    .branches
                    .borrow()
                    .iter()
                    .flat_map(|branch| &branch.published)
                {
                    if !names.contains(&published.name) {
                        names.push(published.name.clone());
                    }
                }
                names.truncate(MOST_BRANCHES);
                self.request(scope, 1, async move |client| {
                    let found = client.branch_pull_requests(&repository, &names).await?;
                    Ok(PullRequestPage {
                        total: found.len(),
                        pull_requests: found,
                        next: None,
                        default_branch: None,
                    })
                });
            }
        }
    }

    pub(super) fn load_more(&self, scope: PullRequestScope) {
        let listing = self.listing(scope);
        let after = listing.next.borrow().clone();
        let (Some(remote), Some(filter), Some(after), false) = (
            self.remote(),
            filter_of(scope),
            after,
            listing.loading.get() || listing.loading_more.get(),
        ) else {
            return;
        };
        listing.loading_more.set(true);
        self.load_pages(scope, remote.repository, filter, 1, Some(after));
    }

    fn load_pages(
        &self,
        scope: PullRequestScope,
        repository: RepositoryName,
        filter: PullRequestFilter,
        pages: usize,
        after: Option<String>,
    ) {
        self.request(scope, pages, async move |client| {
            let mut result = client
                .pull_requests(&repository, filter, after.as_deref())
                .await?;
            for _ in 1..pages {
                let Some(after) = result.next.take() else {
                    break;
                };
                let page = client
                    .pull_requests(&repository, filter, Some(&after))
                    .await?;
                result.pull_requests.extend(page.pull_requests);
                result.next = page.next;
            }
            Ok(result)
        });
    }

    fn request<W, F>(&self, scope: PullRequestScope, pages: usize, work: W)
    where
        W: FnOnce(GitHubClient) -> F + Send + 'static,
        F: Future<Output = Result<PullRequestPage>> + Send + 'static,
    {
        let request = self.listing(scope).requests.start();
        let first = !self.listing(scope).is_loaded();
        self.ask_github(work, move |view, result| {
            if !request.is_latest() {
                return;
            }
            view.signed_out
                .set(matches!(result, Err(Error::Unauthorized)));
            match result {
                Err(Error::Unauthorized) => view.forget(),
                Ok(page) => {
                    if page.default_branch.is_some() {
                        view.default_branch
                            .borrow_mut()
                            .clone_from(&page.default_branch);
                    }
                    view.listing(scope).arrived(page, pages);
                }
                Err(error) => {
                    tracing::warn!(%error, ?scope, "could not load pull requests");
                    view.listing(scope).failed(&error);
                }
            }
            if first || (scope == PullRequestScope::Open && view.compares_all()) {
                view.load_more(scope);
            }
            view.render();
        });
    }

    fn compares_all(&self) -> bool {
        self.compare_all.get() && self.open.pull_requests().len() < MOST_COMPARED
    }

    pub(super) fn compare_with_all(&self) {
        self.compare_all.set(true);
        self.load_more(PullRequestScope::Open);
        self.render();
    }

    pub(super) fn ask_github<T, W, F>(
        &self,
        work: W,
        apply: impl FnOnce(&PullRequestsView, Result<T>) + 'static,
    ) where
        T: Send + 'static,
        W: FnOnce(GitHubClient) -> F + Send + 'static,
        F: Future<Output = Result<T>> + Send + 'static,
    {
        let accounts = Arc::clone(&self.workspace.accounts);
        let chosen = self.workspace.preferences.borrow().account;
        let weak = self.this.clone();
        spawn_ui_future(
            &self.workspace.runtime,
            self.workspace.window.as_weak(),
            async move { accounts.ask(chosen, work).await },
            move |_, result| {
                let refused = matches!(result, Err(Error::Unauthorized));
                if let Some(view) = weak.upgrade() {
                    apply(&view, result);
                    if let Some(context) = view.workspace.context().filter(|_| refused) {
                        context.accounts_changed();
                    }
                }
            },
        );
    }
}

fn filter_of(scope: PullRequestScope) -> Option<PullRequestFilter> {
    match scope {
        PullRequestScope::Open => Some(PullRequestFilter::Open),
        PullRequestScope::Closed => Some(PullRequestFilter::Closed),
        PullRequestScope::Local => None,
    }
}
