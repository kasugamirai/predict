// Unified API client: every request goes through the vite proxy to the Rust backend
async function request(path, options = {}) {
  const resp = await fetch(path, {
    headers: { 'Content-Type': 'application/json' },
    ...options,
  })
  const data = await resp.json().catch(() => ({}))
  if (!resp.ok) {
    throw new Error(data.error || `请求失败 (${resp.status})`)
  }
  return data
}

export const api = {
  health: () => request('/api/health'),
  // (1)(2) Data ingestion
  syncMarkets: (limit = 300) => request(`/api/sync?limit=${limit}`, { method: 'POST' }),
  listMarkets: ({ vertical = true, q = '' } = {}) =>
    request(`/api/markets?vertical=${vertical}&q=${encodeURIComponent(q)}`),
  getMarket: (id) => request(`/api/markets/${encodeURIComponent(id)}`),
  // (1) Social signals: Bluesky search
  blueskySearch: ({ q, sort = 'latest', limit = 25 }) =>
    request(`/api/bluesky/search?q=${encodeURIComponent(q)}&sort=${sort}&limit=${limit}`),
  // (3) Independent AI pricing + bias scan
  analyzeMarket: (id) => request(`/api/markets/${encodeURIComponent(id)}/analyze`, { method: 'POST' }),
  biasScan: () => request('/api/scan'),
  // (4) Judgment workbench
  createJudgment: (input) => request('/api/judgments', { method: 'POST', body: JSON.stringify(input) }),
  listJudgments: () => request('/api/judgments'),
  // (5) Resolution backflow + calibration
  syncResolutions: () => request('/api/resolutions/sync', { method: 'POST' }),
  calibration: () => request('/api/calibration'),
}

export function fmtPct(v, digits = 1) {
  if (v === null || v === undefined || Number.isNaN(v)) return '—'
  return (v * 100).toFixed(digits) + '%'
}

export function fmtNum(v) {
  if (v === null || v === undefined) return '—'
  if (v >= 1_000_000) return (v / 1_000_000).toFixed(1) + 'M'
  if (v >= 1_000) return (v / 1_000).toFixed(1) + 'K'
  return String(Math.round(v))
}

export function fmtDate(s) {
  if (!s) return '—'
  const d = new Date(s)
  if (Number.isNaN(d.getTime())) return s
  return d.toLocaleString('zh-CN', { hour12: false })
}
