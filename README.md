# Rclash 官网

本分支为独立的 Astro + Starlight 官网分支，与 `main` 主仓库代码分离。在分支根目录使用 Node.js 24 与 npm：首次运行 `npm ci`，使用 `npm run check` 检查类型，开发时运行 `npm run dev`。本地查看带 Pagefind 全文搜索的成品时，运行 `npm run build` 后运行 `npm run preview`。静态文件输出在 `dist`。本地开发默认使用根路径。

推送到 `website` 分支后，`.github/workflows/pages.yml` 会自动部署到 [GitHub Pages](https://2716190547.github.io/Rclash/)；`main` 分支每次发布正式版时也会自动触发从 `website` 分支重部署官网。工作流将 Pages 的完整地址传给 `SITE_URL`，Astro 从中提取域名和站点路径。可在本地运行 `SITE_URL=https://2716190547.github.io/Rclash/ npm run build` 构建相同路径的产物。

- **中英双语**：英文根路径（`/`、`/download/`、`/guide/*`）与简体中文路径（`/zh-cn/`、`/zh-cn/download/`、`/zh-cn/guide/*`）。
- **设计系统**：严格对齐主仓库的「暖纸霁蓝 × 暖炭清蓝」体系。
- **内置素材**：`src/assets/` 下已包含水彩插画（`art/`）、品牌花瓣与地区字形（`brand/`）及服务图标（`services/`），分支完全自包含。
- **版本自动同步**：构建期通过 `src/lib/release.ts`（支持 `RCLASH_RELEASE_TAG` 环境变量或 GitHub Releases API，失败时回退到 `FALLBACK_RELEASE_TAG`）自动解析最新正式版与六端共 15 份安装包和配方的下载链接；客户端脚本仅在检测到更高语义化版本时才刷新页面显示，避免被旧缓存覆盖。
