use super::*;

impl AppStore {
    /// Returns whether the current status filter needs a new set of rows.
    pub fn ingest_connections_snapshot(&mut self, snap: ConnectionSnapshot) -> bool {
        let now_secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let changes = self.connections_tracker.ingest(snap, now_secs);
        let changed = changes.affects(self.connections_status_filter);
        if changed {
            self.connection_revision = self.connection_revision.wrapping_add(1);
        }
        changed
    }

    pub(super) fn apply_connection_snapshot(
        &mut self,
        snap: ConnectionSnapshot,
        cx: &mut Context<Self>,
    ) {
        let previous = self.connections_tracker.totals();
        let rows_changed = self.ingest_connections_snapshot(snap);
        if self.nav_page == NavPage::Connections && rows_changed {
            // An in-flight sort will pick up the new revision when it finishes.
            if self.connection_query.is_none() {
                self.recompute_connection_rows(cx);
            }
        } else if previous != self.connections_tracker.totals() {
            // Home and the Closed tab still display live totals.
            cx.notify();
        }
    }

    pub(super) fn recompute_connection_rows(&mut self, cx: &mut Context<Self>) {
        if !self.window_open || self.nav_page != NavPage::Connections {
            return;
        }
        let status = self.connections_status_filter;
        let query = self.connections_search.clone();
        let sort = self.connections_sort.clone();
        let rows = self.connections_tracker.rows_for_status(status);
        let revision = self.connection_revision;
        let task = cx.background_spawn(async move {
            rclash_backend::streams::filter_and_sort_rows(rows, &query, &sort)
        });
        // Changing the query or leaving the page drops the old result receiver.
        self.connection_query = Some(cx.spawn(async move |this, cx| {
            let rows = task.await;
            let _ = this.update(cx, |store, cx| {
                store.connection_query = None;
                store.connections_rows = rows;
                if revision != store.connection_revision {
                    store.recompute_connection_rows(cx);
                }
                cx.notify();
            });
        }));
    }

    pub fn set_connections_filter(
        &mut self,
        filter: ConnectionStatusFilter,
        cx: &mut Context<Self>,
    ) {
        if self.connections_status_filter != filter {
            self.connections_status_filter = filter;
            self.recompute_connection_rows(cx);
            cx.notify();
        }
    }

    pub fn set_connections_sort(
        &mut self,
        sort: Vec<(ConnectionSortColumn, SortDirection)>,
        cx: &mut Context<Self>,
    ) {
        if self.connections_sort != sort {
            self.connections_sort = sort;
            self.recompute_connection_rows(cx);
            cx.notify();
        }
    }

    pub fn select_connection(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        if self.selected_connection_id != id {
            self.selected_connection_id = id;
            cx.notify();
        }
    }

    pub fn set_connections_search(&mut self, query: String, cx: &mut Context<Self>) {
        let changed = !self
            .connections_search
            .trim()
            .eq_ignore_ascii_case(query.trim());
        self.connections_search = query;
        if !changed || !self.window_open || self.nav_page != NavPage::Connections {
            return;
        }
        self.connection_query = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(SEARCH_DEBOUNCE_MS))
                .await;
            let _ = this.update(cx, |store, cx| store.recompute_connection_rows(cx));
        }));
    }

    pub fn close_connection(&mut self, id: String, cx: &mut Context<Self>) {
        self.close_connections(Some(id), cx);
    }

    pub fn close_all_connections(&mut self, cx: &mut Context<Self>) {
        self.close_connections(None, cx);
    }

    fn close_connections(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        let Some(backend) = self.session.backend.clone() else {
            return;
        };
        if id.is_none() || self.selected_connection_id == id {
            self.selected_connection_id = None;
        }
        let epoch = (self.session.epoch, self.window_epoch);
        let close = async move {
            match id {
                Some(id) => backend.close_connection(id).await?,
                None => backend.close_all_connections().await?,
            }
            backend.get_connections().await
        };
        let task = cx.try_global::<TokioBridge>().cloned();
        cx.spawn(async move |this, cx| {
            let result = match task {
                Some(bridge) => match bridge.spawn(close).await {
                    Ok(result) => result,
                    Err(_) => return,
                },
                None => close.await,
            };
            let _ = this.update(cx, |store, cx| {
                if epoch == (store.session.epoch, store.window_epoch) && store.window_open {
                    match result {
                        Ok(snapshot) => store.apply_connection_snapshot(snapshot, cx),
                        Err(err) => store.last_error = Some(err.to_string()),
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }
}
