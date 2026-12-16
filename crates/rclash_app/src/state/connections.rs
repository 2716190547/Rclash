use super::*;

impl AppStore {
    pub fn ingest_connections_snapshot(&mut self, snap: ConnectionSnapshot) {
        let now_secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        Arc::make_mut(&mut self.connections_tracker).ingest(snap, now_secs);
    }

    pub(super) fn recompute_connection_rows(&mut self, cx: &mut Context<Self>) {
        if !self.window_open || self.nav_page != NavPage::Connections {
            return;
        }
        let tracker = self.connections_tracker.clone();
        let status = self.connections_status_filter;
        let query = self.connections_search.clone();
        let sort = self.connections_sort.clone();
        // Replacing the task also cancels delivery of a previous query or snapshot.
        self.connection_query = Some(cx.spawn(async move |this, cx| {
            let rows = cx.background_spawn(async move {
                tracker.filter_and_sort(status, &query, &sort)
            }).await;
            let _ = this.update(cx, |store, cx| {
                store.connections_rows = rows;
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
        self.connections_sort = sort;
        self.recompute_connection_rows(cx);
        cx.notify();
    }

    pub fn select_connection(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        if self.selected_connection_id != id {
            self.selected_connection_id = id;
            cx.notify();
        }
    }

    pub fn set_connections_search(&mut self, query: String, cx: &mut Context<Self>) {
        if self.connections_search == query {
            return;
        }
        self.connections_search = query;
        self.connection_query = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(SEARCH_DEBOUNCE_MS)).await;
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
        let Some(backend) = self.backend.clone() else { return };
        if id.is_none() || self.selected_connection_id == id {
            self.selected_connection_id = None;
        }
        let epoch = (self.telemetry_epoch, self.window_epoch);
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
                if epoch == (store.telemetry_epoch, store.window_epoch) && store.window_open {
                    match result {
                        Ok(snapshot) => {
                            store.ingest_connections_snapshot(snapshot);
                            store.recompute_connection_rows(cx);
                        }
                        Err(err) => store.last_error = Some(err.to_string()),
                    }
                    cx.notify();
                }
            });
        }).detach();
    }
}
