use super::*;

impl AppStore {
    pub fn ingest_connections_snapshot(&mut self, snap: ConnectionSnapshot) {
        let now_secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        self.connections_tracker.ingest(snap, now_secs);
        self.recompute_connection_rows();
    }

    pub fn recompute_connection_rows(&mut self) {
        if !self.window_open || self.nav_page != NavPage::Connections {
            return;
        }
        self.connections_rows = Arc::new(self.connections_tracker.filter_and_sort(
            self.connections_status_filter,
            &self.connections_search,
            &self.connections_sort,
        ));
    }

    pub fn set_connections_filter(
        &mut self,
        filter: ConnectionStatusFilter,
        cx: &mut Context<Self>,
    ) {
        if self.connections_status_filter != filter {
            self.connections_status_filter = filter;
            self.recompute_connection_rows();
            cx.notify();
        }
    }

    pub fn set_connections_sort(
        &mut self,
        sort: Vec<(ConnectionSortColumn, SortDirection)>,
        cx: &mut Context<Self>,
    ) {
        self.connections_sort = sort;
        self.recompute_connection_rows();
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
        if let Some(bridge) = cx.try_global::<TokioBridge>().cloned() {
            let (tx, rx) = async_channel::bounded::<()>(1);
            self.connections_debounce_handle = Some(bridge.spawn_cancellable(async move {
                tokio::time::sleep(Duration::from_millis(SEARCH_DEBOUNCE_MS)).await;
                let _ = tx.send(()).await;
            }));
            cx.spawn(async move |this, cx| {
                if rx.recv().await.is_ok() {
                    let _ = this.update(cx, |store, cx| {
                        store.recompute_connection_rows();
                        cx.notify();
                    });
                }
            })
            .detach();
        } else {
            self.recompute_connection_rows();
            cx.notify();
        }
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
                        Ok(snapshot) => store.ingest_connections_snapshot(snapshot),
                        Err(err) => store.last_error = Some(err.to_string()),
                    }
                    cx.notify();
                }
            });
        }).detach();
    }
}
