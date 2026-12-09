import layout from './shared/layout.css?inline';
import shapes from './shared/shapes.css?inline';
import readability from './shared/readability.css?inline';
// Vite emits separate renderer chunks. CSS is imported as text so the old
// stylesheet can actually be removed, including when revisiting a cached theme.
const renderers = import.meta.glob('./*/render.js');
const styles = import.meta.glob('./*/theme.css', { query: '?inline', import: 'default' });
const manifests = import.meta.glob('./*/theme.json', { import: 'default' });
const loaders = new Map(Object.entries(manifests).map(([path, loadManifest]) => {
  const id = path.split('/')[1];
  return [id, {
    loadRenderer: renderers[`./${id}/render.js`],
    loadStyle: styles[`./${id}/theme.css`],
    loadManifest,
  }];
}));
export const themes = Array.from(loaders.keys(), id => ({id}));
export const themeId = id => loaders.has(id) ? id : 'system';
// Keep authored pixel dimensions in 16px design units.
const scaledCss = css => css.replace(/(-?(?:\d*\.)?\d+)px\b/g, (_, value) => `${Number(value) / 16}rem`);
export const widgetLayoutCss = scaledCss(layout);
export const sharedThemeCss = scaledCss(readability + '\n' + shapes);
export async function allThemes() {
  return (await Promise.all(Object.values(manifests).map(load => load()))).sort((a,b) => Number(b.id === 'system') - Number(a.id === 'system'));
}
export async function loadTheme(id, {includeShared = true} = {}) {
  const { loadRenderer, loadStyle, loadManifest } = loaders.get(themeId(id));
  const [renderer, css, manifest] = await Promise.all([loadRenderer(), loadStyle(), loadManifest()]);
  const logoDisplay = manifest.providerLogos === false ? 'none' : 'inline-flex';
  const themeCss = scaledCss(css);
  return { ...renderer, css: (includeShared ? `${widgetLayoutCss}\n${themeCss}\n${sharedThemeCss}` : themeCss) +
    `\n:root{--provider-logo-display:${logoDisplay}}`, manifest };
}
