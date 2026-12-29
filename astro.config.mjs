import { defineConfig } from 'astro/config';
import starlight from '@astrojs/starlight';

const site = process.env.SITE_URL ? new URL(process.env.SITE_URL) : undefined;

export default defineConfig({
	site: site?.origin,
	base: site?.pathname ?? '/',
	trailingSlash: 'always',
	devToolbar: { enabled: false },
	integrations: [
		starlight({
			title: 'Rclash',
			disable404Route: true,
			favicon: '/favicon.svg',
			logo: {
				light: './src/assets/logo-light.svg',
				dark: './src/assets/logo-dark.svg',
			},
			defaultLocale: 'root',
			locales: {
				root: { label: 'English', lang: 'en' },
				'zh-cn': { label: '简体中文', lang: 'zh-CN' },
			},
			social: [{ icon: 'github', label: 'GitHub', href: 'https://github.com/2716190547/Rclash' }],
			customCss: ['./src/styles/docs.css'],
			components: {
				Head: './src/components/DocsHead.astro',
			},
			expressiveCode: {
				themes: ['vitesse-dark', 'vitesse-light'],
				defaultProps: {
					frame: 'code',
				},
				styleOverrides: {
					borderRadius: '0.5rem',
					borderWidth: '1px',
					borderColor: 'var(--sl-color-hairline-light)',
					codeFontFamily: 'var(--__sl-font-mono)',
					codeFontSize: '0.875rem',
					codeLineHeight: '1.65',
					codeBackground: 'var(--rc-code-bg)',
					frames: {
						frameBoxShadowCssValue: 'none',
						editorBackground: 'var(--rc-code-bg)',
						terminalBackground: 'var(--rc-code-bg)',
						editorTabBarBackground: 'var(--rc-chrome)',
						editorTabBarBorderBottomColor: 'var(--sl-color-hairline-light)',
						editorActiveTabBackground: 'var(--rc-code-bg)',
						editorActiveTabIndicatorTopColor: 'var(--sl-color-accent)',
						terminalTitlebarBackground: 'var(--rc-chrome)',
						terminalTitlebarBorderBottomColor: 'var(--sl-color-hairline-light)',
						inlineButtonForeground: 'var(--sl-color-gray-3)',
						inlineButtonBorder: 'var(--sl-color-hairline-light)',
					},
				},
			},
			sidebar: [
				{
					label: 'Get Started',
					translations: { 'zh-CN': '开始使用' },
					items: [
						{ slug: 'guide/quickstart' },
						{ slug: 'download' },
						{ slug: 'guide/mobile' },
						{ slug: 'guide/web' },
					],
				},
				{
					label: 'User Guide',
					translations: { 'zh-CN': '使用教程' },
					items: [
						{ slug: 'guide/profiles' },
						{ slug: 'guide/proxies' },
						{ slug: 'guide/traffic' },
						{ slug: 'guide/cores' },
						{ slug: 'guide/desktop' },
					],
				},
				{
					label: 'Advanced & Help',
					translations: { 'zh-CN': '进阶与排查' },
					items: [
						{ slug: 'guide/overrides' },
						{ slug: 'guide/dns' },
						{ slug: 'guide/faq' },
						{ slug: 'changelog' },
					],
				},
			],
		}),
	],
});
