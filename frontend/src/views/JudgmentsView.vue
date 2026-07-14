<script setup>
import { ref, computed, onMounted } from 'vue'
import { api, fmtPct, fmtDate } from '../api'

const items = ref([])
const loading = ref(true)
const syncing = ref(false)
const error = ref('')
const syncMsg = ref('')

async function load() {
  loading.value = true
  error.value = ''
  try {
    items.value = await api.listJudgments()
  } catch (e) {
    error.value = e.message
  } finally {
    loading.value = false
  }
}

async function syncResolutions() {
  syncing.value = true
  error.value = ''
  try {
    const r = await api.syncResolutions()
    syncMsg.value = `检查了 ${r.checked} 个市场，新增结算 ${r.newly_resolved} 个`
    await load()
  } catch (e) {
    error.value = e.message
  } finally {
    syncing.value = false
  }
}

const totalPnl = computed(() =>
  items.value.reduce((s, j) => s + (j.pnl ?? 0), 0)
)

onMounted(load)
</script>

<template>
  <div class="panel">
    <div class="toolbar" style="margin-bottom:6px">
      <h2 style="margin:0">判断日志 · 决策账本</h2>
      <div class="spacer"></div>
      <span class="muted" v-if="syncMsg">{{ syncMsg }}</span>
      <button @click="syncResolutions" :disabled="syncing">
        <span v-if="syncing" class="spinner"></span>{{ syncing ? '回流中…' : '同步结算结果' }}
      </button>
    </div>
    <div class="sub">
      全部决策可回放 · 已结算累计盈亏
      <strong :class="totalPnl >= 0 ? 'pos' : 'neg'">{{ totalPnl.toFixed(2) }} USDC</strong>
    </div>

    <div v-if="error" class="error-banner">{{ error }}</div>
    <div v-if="loading" class="muted"><span class="spinner"></span>加载中…</div>
    <div v-else-if="items.length === 0" class="muted">还没有判断记录。去偏差扫描里挑一个市场开始。</div>

    <table v-else>
      <thead>
        <tr>
          <th>时间</th>
          <th style="width:32%">市场</th>
          <th>决策</th>
          <th class="num">AI P</th>
          <th class="num">入场价</th>
          <th class="num">仓位</th>
          <th>结果</th>
          <th class="num">盈亏</th>
          <th>理由</th>
        </tr>
      </thead>
      <tbody>
        <tr v-for="j in items" :key="j.id">
          <td class="muted" style="white-space:nowrap">{{ fmtDate(j.created_at) }}</td>
          <td><RouterLink :to="`/markets/${j.market_id}`">{{ j.question }}</RouterLink></td>
          <td>
            <span class="badge" :class="{ green: j.decision === 'bet', red: j.decision === 'pass', amber: j.decision === 'rejudge' }">
              {{ { bet: '下注', pass: '放弃', rejudge: '改判' }[j.decision] }}
            </span>
            <span v-if="j.direction" class="muted" style="margin-left:4px">{{ j.direction.toUpperCase() }}</span>
          </td>
          <td class="num">{{ fmtPct(j.ai_probability) }}</td>
          <td class="num">{{ fmtPct(j.entry_price) }}</td>
          <td class="num">{{ j.stake ?? '—' }}</td>
          <td>
            <span v-if="j.resolution_outcome" class="badge" :class="j.resolution_outcome === 'yes' ? 'green' : 'red'">
              {{ j.resolution_outcome.toUpperCase() }}
            </span>
            <span v-else class="muted">未结算</span>
          </td>
          <td class="num" :class="j.pnl > 0 ? 'pos' : j.pnl < 0 ? 'neg' : ''">
            {{ j.pnl != null ? j.pnl.toFixed(2) : '—' }}
          </td>
          <td style="max-width:280px">{{ j.reason }}</td>
        </tr>
      </tbody>
    </table>
  </div>
</template>
