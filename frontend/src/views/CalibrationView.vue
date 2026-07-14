<script setup>
import { ref, onMounted } from 'vue'
import { api, fmtPct } from '../api'

const data = ref(null)
const loading = ref(true)
const error = ref('')

async function load() {
  loading.value = true
  error.value = ''
  try {
    data.value = await api.calibration()
  } catch (e) {
    error.value = e.message
  } finally {
    loading.value = false
  }
}

function fmtBrier(v) {
  return v == null ? '—' : v.toFixed(4)
}

onMounted(load)
</script>

<template>
  <div>
    <div v-if="error" class="error-banner">{{ error }}</div>
    <div v-if="loading" class="muted"><span class="spinner"></span>加载中…</div>

    <template v-else-if="data">
      <div class="panel">
        <h2>校准库</h2>
        <div class="sub">
          AI 独立定价 · 市场基线 · 人工改判三方对照 — 已结算样本 {{ data.resolved_markets }} 个市场
        </div>

        <table>
          <thead>
            <tr>
              <th>预测方</th>
              <th class="num">样本 n</th>
              <th class="num">Brier 分数 ↓</th>
              <th class="num">方向命中率 ↑</th>
            </tr>
          </thead>
          <tbody>
            <tr>
              <td><span class="badge blue">AI 独立定价</span></td>
              <td class="num">{{ data.ai.n }}</td>
              <td class="num">{{ fmtBrier(data.ai.brier) }}</td>
              <td class="num">{{ fmtPct(data.ai.hit_rate) }}</td>
            </tr>
            <tr>
              <td><span class="badge">市场基线（定价时价格）</span></td>
              <td class="num">{{ data.market_baseline.n }}</td>
              <td class="num">{{ fmtBrier(data.market_baseline.brier) }}</td>
              <td class="num">{{ fmtPct(data.market_baseline.hit_rate) }}</td>
            </tr>
            <tr>
              <td><span class="badge amber">人的改判</span></td>
              <td class="num">{{ data.human_rejudge.n }}</td>
              <td class="num">{{ fmtBrier(data.human_rejudge.brier) }}</td>
              <td class="num">{{ fmtPct(data.human_rejudge.hit_rate) }}</td>
            </tr>
          </tbody>
        </table>
      </div>

      <div class="panel">
        <h2>AI 校准曲线</h2>
        <div class="sub">预测概率 vs 实际发生率</div>
        <table>
          <thead>
            <tr><th>概率桶</th><th class="num">n</th><th class="num">平均预测</th><th class="num">实际发生率</th><th style="width:40%">对比</th></tr>
          </thead>
          <tbody>
            <tr v-for="b in data.ai.buckets" :key="b.bucket">
              <td>{{ b.bucket }}</td>
              <td class="num">{{ b.n }}</td>
              <td class="num">{{ fmtPct(b.predicted) }}</td>
              <td class="num">{{ fmtPct(b.actual) }}</td>
              <td>
                <div class="barwrap" v-if="b.n > 0">
                  <div class="bar predicted" :style="{ width: (b.predicted * 100) + '%' }"></div>
                  <div class="bar actual" :style="{ width: (b.actual * 100) + '%' }"></div>
                </div>
              </td>
            </tr>
          </tbody>
        </table>
        <div class="legend muted">
          <span><i class="dot predicted"></i>预测</span>
          <span><i class="dot actual"></i>实际</span>
        </div>
      </div>

      <div class="panel">
        <h2>下注账本</h2>
        <div class="stat-grid">
          <div class="stat">
            <div class="label">已结算下注数</div>
            <div class="value">{{ data.bets.n }}</div>
          </div>
          <div class="stat">
            <div class="label">命中率</div>
            <div class="value">{{ fmtPct(data.bets.hit_rate) }}</div>
          </div>
          <div class="stat">
            <div class="label">总仓位</div>
            <div class="value">{{ data.bets.total_stake.toFixed(2) }}</div>
          </div>
          <div class="stat">
            <div class="label">总盈亏</div>
            <div class="value" :class="data.bets.total_pnl >= 0 ? 'pos' : 'neg'">
              {{ data.bets.total_pnl.toFixed(2) }}
            </div>
          </div>
          <div class="stat">
            <div class="label">仓位回报率</div>
            <div class="value" :class="(data.bets.return_on_stake ?? 0) >= 0 ? 'pos' : 'neg'">
              {{ fmtPct(data.bets.return_on_stake) }}
            </div>
          </div>
        </div>
      </div>
    </template>
  </div>
</template>

<style scoped>
.barwrap { display: flex; flex-direction: column; gap: 2px; }
.bar { height: 6px; border-radius: 3px; min-width: 2px; }
.bar.predicted { background: var(--accent); }
.bar.actual { background: var(--green); }
.legend { display: flex; gap: 16px; font-size: 12px; margin-top: 8px; }
.dot { display: inline-block; width: 10px; height: 10px; border-radius: 3px; margin-right: 5px; vertical-align: -1px; }
.dot.predicted { background: var(--accent); }
.dot.actual { background: var(--green); }
</style>
