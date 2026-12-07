// Resolve the painted ancestor stack, including translucent card surfaces.
const canvas = document.createElement('canvas'); canvas.width = canvas.height = 1;
const context = canvas.getContext('2d', { willReadFrequently: true });
export const rgba = value => { context.clearRect(0,0,1,1); context.fillStyle=value; context.fillRect(0,0,1,1); return [...context.getImageData(0,0,1,1).data].map((v,i)=>i===3?v/255:v); };
// Each readback creates ImageData and a pixel buffer. Share it within this paint pass.
function computedColorReader() {
  const colors = new Map();
  return value => {
    if (!colors.has(value)) colors.set(value, rgba(value));
    return colors.get(value);
  };
}
export function luminance(rgb) { return rgb.slice(0, 3).map(v => { v /= 255; return v <= .04045 ? v / 12.92 : ((v + .055) / 1.055) ** 2.4; }).reduce((s, v, i) => s + v * [.2126, .7152, .0722][i], 0); }
export function contrast(a, b) { const x = luminance(a), y = luminance(b); return (Math.max(x, y) + .05) / (Math.min(x, y) + .05); }
export function surface(element, readColor = rgba) {
  const layers = [];
  for (let node = element; node; node = node.parentElement) layers.unshift(readColor(getComputedStyle(node).backgroundColor));
  let result = [128, 128, 128];
  for (const layer of layers) { const alpha = layer[3] ?? 1; if (layer.length >= 3) result = result.map((v, i) => layer[i] * alpha + v * (1 - alpha)); }
  return result;
}
export function contrastColor(source, background, minimum) {
  const alpha = source[3] ?? 1;
  const color = source.slice(0, 3).map((v, i) => v * alpha + background[i] * (1 - alpha));
  if (contrast(color, background) >= minimum) return null;
  const target = luminance(background) > .179 ? 0 : 255;
  for (let amount = 1; amount <= 100; amount++) {
    const candidate = color.map(v => Math.round(v + (target - v) * amount / 100));
    if (contrast(candidate, background) >= minimum) return `rgb(${candidate.join(',')})`;
  }
  return `rgb(${target},${target},${target})`;
}
export function repairTextContrast(root) {
  const readColor = computedColorReader();
  const elements = [...root.querySelectorAll('*')].filter(el => [...el.childNodes].some(node => node.nodeType === Node.TEXT_NODE && node.textContent.trim()));
  for (const el of elements) el.style.removeProperty('color');
  for (const el of elements) {
    if (!el.getClientRects().length) continue;
    const color = contrastColor(readColor(getComputedStyle(el).color), surface(el, readColor), 4.7);
    if (color) el.style.setProperty('color', color, 'important');
  }
}

export function repairHistorySeries(widget) {
  const readColor = computedColorReader();
  for (const chart of widget.querySelectorAll('.history-bars,.history-model-bar,.history-legend,.history-heat,.history-quota-peaks')) {
    const background = surface(chart, readColor);
    const inkBySeries = new Map();
    const legend = chart.classList.contains('history-legend');
    const repairs = [...chart.querySelectorAll(legend ? 'span' : 'i:not(.history-quota-peak-empty)')].map(mark => {
      const series = mark.style.getPropertyValue('--history-series');
      if (!inkBySeries.has(series)) {
        const paint = getComputedStyle(mark, legend ? '::before' : null).backgroundColor;
        inkBySeries.set(series, contrastColor(readColor(paint), background, 3.2));
      }
      return [mark, inkBySeries.get(series)];
    });
    for (const [mark, ink] of repairs) if (ink) mark.style.setProperty('--history-series-ink', ink);
  }
}
