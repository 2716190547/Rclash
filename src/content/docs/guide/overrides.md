---
title: Profile Overrides
description: Layer YAML merges and JS scripts without modifying your upstream subscription.
---

These steps cover desktop builds. Mobile builds skip JavaScript overrides.

Overrides are applied when Rclash builds the runtime configuration, keeping your local tweaks intact across remote subscription updates.

## Choose a Scope

Open **Profiles → Profiles & Overrides**:

- **Profile Overrides** applies only to the selected profile—recommended for initial testing.
- **Global Overrides** applies across all profiles for shared preferences.

## Example: Adjust Connection Keep-Alive

If your active core supports `keep-alive-idle`, add a **+ YAML Merge** block under **Profile Overrides** (value in seconds):

```yaml
keep-alive-idle: 60
```

Click **Run Pipeline**, verify validation passes, and inspect **Preview Diff** to confirm the change. If validation fails, check the field and line number reported in the sandbox console.

## When to Use Scripts

Use **+ JS Script** when you need conditional rule filtering or programmatic group updates. Only run scripts you understand and trust, and validate on a single profile before promoting to global scope.
