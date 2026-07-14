<script setup>
import { ref, computed, onMounted } from 'vue'
import { api, fmtPct, fmtNum, fmtDate } from '../api'
import EdgeBadge from '../components/EdgeBadge.vue'
import BlueskyPanel from '../components/BlueskyPanel.vue'

const props = defineProps({ id: { type: String, required: true } })

const market = ref(null)
const loading = ref(true)
const analyzing = ref(false)
const error = ref('')

// (4) Judgment workbench form
const decision = ref('bet')
const direction = ref('yes')
const stake = ref(10)
const humanProbability = ref(null)
const reason = ref('')
const submitting = ref(false)
const submitOk = ref('')

const latestEstimate = computed(() => market.value?.estimates?.[0] ?? null)
const edge = computed(() => {
  const e = latestEstimate.value
  if (!e || market.value?.yes_price == null) return null
  return e.probability - market.value.yes_price
})

async function load() {
  loading.value = true
  error.value = ''
  try {
    market.value = await api.getMarket(props.id)
  } catch (e) {
    error.value = e.message
  } finally {
    loading.value = false
  }
}

async function analyze() {
  analyzing.value = true
  error.value = ''
  try {
    await api.analyzeMarket(props.id)
    await load()
  } catch (e) {
    error.value = e.message
  } finally {
    analyzing.value = false
  }
}

async function submitJudgment() {
  submitting.value = true
  error.value = ''
  submitOk.value = ''
  try {
    await api.createJudgment({
      market_id: props.id,
      ai_estimate_id: latestEstimate.value?.id ?? null,
      decision: decision.value,
      direction: decision.value === 'bet' ? direction.value : null,
      stake: decision.value === 'bet' ? Number(stake.value) : null,
      human_probability:
        decision.value === 'rejudge' && humanProbability.value !== null && humanProbability.value !== ''
          ? Number(humanProbability.value)
          : null,
      reason: reason.value,
    })
    submitOk.value = '判断已记录'
    reason.value = ''
    await load()
  } catch (e) {
    error.value = e.message
  } finally {
    submitting.value = false
  }
}

onMounted(load)
</script>

<template>
  <div>
    <div v-if="error" class="error-banner">{{ error }}</div>
    <div v-if="loading" class="muted"><span class="spinner"></span>加载中…</div>

    <template v-else-if="market">
      <!-- Market overview -->
      <div class="panel">
        <div class="toolbar" style="margin-bottom:6px">
          <h2 style="margin:0">{{ market.question }}</h2>
          <div class="spacer"></div>
          <span v-if="market.closed" class="badge red">已结算</span>
          <span v-else class="badge green">进行中</span>
          <span v-if="market.in_vertical" class="badge blue">垂类</span>
        </div>
        <div class="sub">
          来源：{{ market.source }} · 抓取于 {{ fmtDate(market.fetched_at) }} · 更新于 {{ fmtDate(market.updated_at) }}
          · <a :href="`https://polymarket.com/market/${market.slug}`" target="_blank" v-if="market.slug">在 Polymarket 查看 ↗</a>
        </div>
        <div class="stat-grid">
          <div class="stat">
            <div class="label">市场价（Yes 隐含概率）</div>
            <div class="value">{{ fmtPct(market.yes_price) }}</div>
          </div>
          <div class="stat">
            <div class="label">AI 独立估计</div>
            <div class="value">{{ fmtPct(latestEstimate?.probability) }}</div>
            <div class="hint" v-if="latestEstimate">置信度 {{ fmtPct(latestEstimate.confidence, 0) }}</div>
          </div>
          <div class="stat">
            <div class="label">偏差（AI − 市场）</div>
            <div class="value"><EdgeBadge :edge="edge" /></div>
          </div>
          <div class="stat">
            <div class="label">成交量 / 流动性</div>
            <div class="value">{{ fmtNum(market.volume) }}</div>
            <div class="hint">流动性 {{ fmtNum(market.liquidity) }}</div>
          </div>
          <div class="stat">
            <div class="label">结算截止</div>
            <div class="value" style="font-size:15px">{{ fmtDate(market.end_date) }}</div>
          </div>
          <div class="stat" v-if="market.resolution">
            <div class="label">结算结果</div>
            <div class="value" :class="market.resolution.outcome === 'yes' ? 'pos' : 'neg'">
              {{ market.resolution.outcome.toUpperCase() }}
            </div>
            <div class="hint">{{ fmtDate(market.resolution.resolved_at) }}</div>
          </div>
        </div>
        <details style="margin-top:12px" v-if="market.description">
          <summary class="muted" style="cursor:pointer">事件描述 / 结算规则</summary>
          <p class="muted" style="white-space:pre-wrap; font-size:13px">{{ market.description }}</p>
        </details>
      </div>

      <!-- (3) AI analysis layer -->
      <div class="panel">
        <div class="toolbar" style="margin-bottom:6px">
          <h2 style="margin:0">AI 独立定价</h2>
          <div class="spacer"></div>
          <button @click="analyze" :disabled="analyzing || market.closed">
            <span v-if="analyzing" class="spinner"></span>
            {{ analyzing ? '定价中（可能需要 1–3 分钟）…' : latestEstimate ? '重新定价' : '运行 AI 定价' }}
          </button>
        </div>
        <div class="sub">独立于市场价的概率估计 · 全证据链可溯源</div>

        <div v-if="!latestEstimate" class="muted">尚未定价。点击「运行 AI 定价」开始。</div>

        <div v-for="(e, idx) in market.estimates" :key="e.id" class="estimate" :class="{ stale: idx > 0 }">
          <div class="toolbar" style="margin-bottom:4px">
            <strong>P(Yes) = {{ fmtPct(e.probability) }}</strong>
            <span class="badge amber">置信度 {{ fmtPct(e.confidence, 0) }}</span>
            <span class="badge" v-if="e.market_price_at_estimate != null">
              定价时市场价 {{ fmtPct(e.market_price_at_estimate) }}
            </span>
            <div class="spacer"></div>
            <span class="muted" style="font-size:12px">{{ e.model }} · {{ fmtDate(e.created_at) }}</span>
          </div>
          <p style="white-space:pre-wrap; font-size:13px; margin:8px 0">{{ e.reasoning }}</p>

          <div v-if="e.evidence?.length">
            <div class="muted" style="font-size:12px; margin-bottom:4px">证据链（每条附一手来源）：</div>
            <ul class="evidence">
              <li v-for="(ev, i) in e.evidence" :key="i">
                {{ ev.claim }}
                <div class="src">来源：<template v-if="/^https?:/.test(ev.source)"><a :href="ev.source" target="_blank">{{ ev.source }}</a></template><template v-else>{{ ev.source }}</template></div>
              </li>
            </ul>
          </div>

          <div v-if="e.key_uncertainties?.length" style="margin-top:8px">
            <div class="muted" style="font-size:12px; margin-bottom:4px">关键不确定性：</div>
            <ul class="uncertainty">
              <li v-for="(u, i) in e.key_uncertainties" :key="i">{{ u }}</li>
            </ul>
          </div>
        </div>
      </div>

      <!-- (1) Social signals: related Bluesky discussion -->
      <BlueskyPanel :question="market.question" />

      <!-- (4) Judgment workbench (the only human node, deliberately narrow) -->
      <div class="panel">
        <h2>判断工作台</h2>
        <div class="sub">每笔决策附结构化理由，带时间戳与结果验证</div>

        <div v-if="market.closed" class="muted">市场已结算，判断入口关闭。</div>
        <form v-else @submit.prevent="submitJudgment" class="judge-form">
          <div class="row">
            <label>决策</label>
            <select v-model="decision">
              <option value="bet">下注（值得做）</option>
              <option value="pass">放弃（不值得做）</option>
              <option value="rejudge">改判（AI 的 P 不对，给出我的 P）</option>
            </select>

            <template v-if="decision === 'bet'">
              <label>方向</label>
              <select v-model="direction">
                <option value="yes">Yes</option>
                <option value="no">No</option>
              </select>
              <label>仓位（USDC）</label>
              <input type="number" v-model="stake" min="0.01" step="0.01" style="width:100px" />
            </template>

            <template v-if="decision === 'rejudge'">
              <label>我的概率估计</label>
              <input
                type="number" v-model="humanProbability" min="0" max="1" step="0.01"
                placeholder="0–1" style="width:100px"
              />
            </template>
          </div>

          <textarea
            v-model="reason" rows="3"
            placeholder="判断理由（必填）"
          ></textarea>

          <div class="toolbar" style="margin:10px 0 0">
            <button type="submit" :disabled="submitting">
              <span v-if="submitting" class="spinner"></span>记录判断
            </button>
            <span class="pos" v-if="submitOk">{{ submitOk }}</span>
          </div>
        </form>

        <div v-if="market.judgments?.length" style="margin-top:16px">
          <div class="muted" style="font-size:12px; margin-bottom:6px">该市场的判断记录：</div>
          <table>
            <thead>
              <tr><th>时间</th><th>决策</th><th>方向</th><th class="num">仓位</th><th class="num">入场价</th><th class="num">人给的 P</th><th>理由</th></tr>
            </thead>
            <tbody>
              <tr v-for="j in market.judgments" :key="j.id">
                <td class="muted" style="white-space:nowrap">{{ fmtDate(j.created_at) }}</td>
                <td>
                  <span class="badge" :class="{ green: j.decision === 'bet', red: j.decision === 'pass', amber: j.decision === 'rejudge' }">
                    {{ { bet: '下注', pass: '放弃', rejudge: '改判' }[j.decision] }}
                  </span>
                </td>
                <td>{{ j.direction?.toUpperCase() || '—' }}</td>
                <td class="num">{{ j.stake ?? '—' }}</td>
                <td class="num">{{ fmtPct(j.entry_price) }}</td>
                <td class="num">{{ fmtPct(j.human_probability) }}</td>
                <td style="max-width:340px">{{ j.reason }}</td>
              </tr>
            </tbody>
          </table>
        </div>
      </div>
    </template>
  </div>
</template>

<style scoped>
.estimate {
  border: 1px solid var(--glass-border);
  border-radius: 14px;
  padding: 14px 16px;
  margin-top: 10px;
  background: rgba(255, 255, 255, 0.045);
  backdrop-filter: blur(16px);
  -webkit-backdrop-filter: blur(16px);
  box-shadow: inset 0 1px 0 rgba(255, 255, 255, 0.07);
}
.estimate.stale { opacity: 0.6; }
.evidence { margin: 0; padding-left: 18px; font-size: 13px; }
.evidence li { margin-bottom: 6px; }
.evidence .src { color: var(--muted); font-size: 12px; word-break: break-all; }
.uncertainty { margin: 0; padding-left: 18px; font-size: 13px; color: var(--amber); }
.judge-form .row { display: flex; gap: 10px; align-items: center; flex-wrap: wrap; margin-bottom: 10px; }
.judge-form label { color: var(--muted); font-size: 12.5px; }
.judge-form textarea { width: 100%; }
</style>
