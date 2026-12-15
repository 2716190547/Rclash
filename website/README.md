# Rclash 官网

在 `website` 目录使用 Node.js 24 与 npm。首次运行 `npm ci`，使用 `npm run check` 检查类型，开发时运行 `npm run dev`。本地查看带 Pagefind 全文搜索的成品时，运行 `npm run build` 后运行 `npm run preview`。静态文件输出在 `dist`。本地开发默认使用根路径。

推送官网或共用素材到 `main` 后，`.github/workflows/pages.yml` 会自动部署到 [GitHub Pages](https://2716190547.github.io/Rclash/)。工作流将 Pages 的完整地址传给 `SITE_URL`，Astro 从中提取域名和站点路径。可在本地运行 `SITE_URL=https://2716190547.github.io/Rclash/ npm run build` 构建相同路径的产物。

- **中英双语**：英文根路径（`/`、`/download/`、`/guide/*`）与简体中文路径（`/zh-cn/`、`/zh-cn/download/`、`/zh-cn/guide/*`）。
- **设计系统**：严格对齐 `docs/design/design-system.md` 与 `crates/rclash_core/src/theme.rs` 的「暖纸霁蓝 × 暖炭清蓝」体系。
- **水彩插画**：`src/assets/art/` 下包含浅色主舞台（`hero-watercolor-light.jpg`）、深色主舞台（`hero-watercolor-dark.jpg`）与薄雾画框底图（`band-watercolor-mist.jpg`）。
- **版本元数据**：静态回退信息位于 `src/lib/release.ts`，客户端自动拉取 GitHub Releases API 同步最新版本与下载链接。
