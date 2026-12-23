use crate::ProfileStore;
use rclash_core::{
    config::ProfileIndex,
    models::{Profile, ProfileKind},
    CoreError,
};

pub struct Labels {
    pub toggle: &'static str,
    pub cycle: &'static str,
    pub details: String,
}

pub fn labels(profile: &Profile, locale: rclash_core::config::SupportedLocale) -> Option<Labels> {
    let ProfileKind::Subscription {
        schedule,
        update_interval_mins,
        ..
    } = &profile.kind
    else {
        return None;
    };
    let chinese = locale == rclash_core::config::SupportedLocale::ZhCn;
    let toggle = match (chinese, schedule.disabled) {
        (true, true) => "自动更新关",
        (true, false) => "自动更新开",
        (false, true) => "Auto off",
        (false, false) => "Auto on",
    };
    let cycle = if chinese { "切换周期" } else { "Interval" };
    let minutes = rclash_core::models::SubscriptionSchedule {
        custom_minutes: schedule.custom_minutes,
        ..Default::default()
    }
    .minutes(*update_interval_mins)?;
    let prefix = match (chinese, schedule.custom_minutes.is_none()) {
        (true, true) => "默认 ",
        (false, true) => "Default ",
        _ => "",
    };
    let period = if minutes % 60 == 0 {
        format!("{prefix}{} h", minutes / 60)
    } else {
        format!("{prefix}{minutes} min")
    };
    let status = match (
        chinese,
        schedule.failed_at.is_some(),
        schedule.checked_at.is_some(),
    ) {
        (true, true, _) => "上次失败",
        (false, true, _) => "Failed",
        (true, false, true) => "上次成功",
        (false, false, true) => "Updated",
        (true, ..) => "待检查",
        _ => "Pending",
    };
    let current = now();
    let details = match next_check(profile, current) {
        None => format!("{period}   {status}"),
        Some(time) => {
            let remaining = time.saturating_sub(current).div_ceil(60);
            if chinese {
                format!("{period}   {status}   {remaining} 分钟后检查")
            } else {
                format!("{period}   {status}   Next in {remaining} min")
            }
        }
    };
    Some(Labels {
        toggle,
        cycle,
        details,
    })
}

pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

pub fn next_check(profile: &Profile, current: u64) -> Option<u64> {
    let ProfileKind::Subscription {
        schedule,
        update_interval_mins,
        ..
    } = &profile.kind
    else {
        return None;
    };
    let interval = schedule.minutes(*update_interval_mins)? * 60;
    if let Some(failed) = schedule.failed_at.filter(|time| *time <= current) {
        let exponent = schedule.failures.saturating_sub(1).min(7);
        return Some(failed.saturating_add((300u64 << exponent).min(6 * 3600)));
    }
    let last = schedule
        .checked_at
        .or_else(|| profile.updated_at.as_deref()?.parse().ok());
    Some(
        last.filter(|time| *time <= current)
            .map_or(0, |time| time.saturating_add(interval)),
    )
}

pub fn due(index: &ProfileIndex, current: u64, skip: Option<&str>) -> Option<String> {
    index
        .profiles
        .iter()
        .filter(|profile| Some(profile.id.as_str()) != skip)
        .filter_map(|profile| {
            let time = next_check(profile, current)?;
            (time <= current).then_some((time, &profile.id))
        })
        .min_by_key(|(time, _)| *time)
        .map(|(_, id)| id.clone())
}

#[derive(Clone, Copy)]
pub enum ScheduleChange {
    Toggle,
    Cycle,
    Failed(u64),
}

impl ScheduleChange {
    pub fn save(
        self,
        store: &ProfileStore,
        index: &mut ProfileIndex,
        id: &str,
    ) -> Result<(), CoreError> {
        if store.try_load_index()? != *index {
            return Err(CoreError::Validation("Subscription library changed".into()));
        }
        let mut next = index.clone();
        let profile = next
            .profiles
            .iter_mut()
            .find(|profile| profile.id == id)
            .ok_or_else(|| CoreError::NotFound("Subscription".into()))?;
        let ProfileKind::Subscription { schedule, .. } = &mut profile.kind else {
            return Err(CoreError::Validation("Expected subscription".into()));
        };
        match self {
            Self::Toggle => schedule.disabled = !schedule.disabled,
            Self::Cycle => {
                schedule.custom_minutes = match schedule.custom_minutes {
                    None => Some(60),
                    Some(60) => Some(360),
                    Some(360) => Some(720),
                    Some(720) => Some(1440),
                    _ => None,
                }
            }
            Self::Failed(time) => {
                schedule.failed_at = Some(time);
                schedule.failures = schedule.failures.saturating_add(1);
            }
        }
        store.save_index(&next)?;
        *index = next;
        Ok(())
    }
}

#[test]
fn overdue_profiles_take_turns_and_failures_back_off() {
    let dir = tempfile::tempdir().unwrap();
    let store = ProfileStore::new(rclash_core::config::AppPaths {
        config_dir: dir.path().join("config"),
        data_dir: dir.path().join("data"),
    });
    let mut index = ProfileIndex::default();
    for name in ["one", "two"] {
        store
            .create_subscription_profile(
                &mut index,
                name,
                "https://example.invalid",
                "rules: []",
                None,
                Some(60),
                None,
            )
            .unwrap();
    }
    index.profiles[0].updated_at = Some("100".into());
    index.profiles[1].updated_at = None;
    store.save_index(&index).unwrap();
    let first = index.profiles[0].id.clone();
    let second = index.profiles[1].id.clone();
    assert_eq!(due(&index, 3699, Some(&second)), None);
    assert_eq!(due(&index, 3700, None), Some(second.clone()));
    ScheduleChange::Failed(3700)
        .save(&store, &mut index, &second)
        .unwrap();
    assert_eq!(due(&index, 3999, None), Some(first.clone()));
    assert_eq!(due(&index, 4000, Some(&first)), Some(second.clone()));
    ScheduleChange::Toggle
        .save(&store, &mut index, &second)
        .unwrap();
    assert_eq!(
        due(&store.try_load_index().unwrap(), 9000, Some(&first)),
        None
    );
}
