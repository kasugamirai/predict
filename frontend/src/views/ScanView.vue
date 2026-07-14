<script setup>
import { ref, computed, onMounted } from 'vue'
import { api, fmtPct, fmtNum, fmtDate } from '../api'
import EdgeBadge from '../components/EdgeBadge.vue'

const markets = ref([])
const loading = ref(false)
const syncing = ref(false)
const error = ref('')
const verticalOnly = ref(true)
const keyword = ref('')
const tab = ref('scan') // scan = priced markets ordered by edge; all = every market

async function load() {
  loading.value = true
  error.value = ''
  try {
    markets.value =
      tab.value === 'scan'
        ? await api.biasScan()
        : await api.listMarkets({ vertical: verticalOnly.value, q: keyword.value })
  } catch (e) {
    error.value = e.message
  } finally {
    loading.value = false
  }
}

async function sync() {
  syncing.value = true
  error.value = ''
  try {
    const r = await api.syncMarkets(300)
    await load()
    error.value = ''
    lastSync.value = `已同步 ${r.upserted} 个市场（其中垂类 ${r.in_vertical} 个）`
  } catch (e) {
    error.value = e.message
  } finally {
    syncing.value = false
  }
}

const lastSync = ref('')

const rows = computed(() => markets.value)

function switchTab(t) {
  tab.value = t
  load()
}

onMounted(load)
</script>

<template>
  <div>
    <div class="panel">
      <h2>偏差扫描</h2>
      <div class="sub">AI 独立定价 × Polymarket 市场价，按偏差信号强度排序</div>

      <div class="toolbar">
        <button class="ghost" :class="{ active: tab === 'scan' }" @click="switchTab('scan')">
          已定价（按偏差排序）
        </button>
        <button class="ghost" :class="{ active: tab === 'all' }" @click="switchTab('all')">
          全部市场
        </button>
        <template v-if="tab === 'all'">
          <label class="muted" style="display:flex;align-items:center;gap:6px">
            <input type="checkbox" v-model="verticalOnly" @change="load" style="width:auto" />
            只看垂类
          </label>
          <input v-model="keyword" placeholder="关键词过滤…" @keyup.enter="load" />
          <button class="ghost" @click="load">搜索</button>
        </template>
        <div class="spacer"></div>
        <span class="muted" v-if="lastSync">{{ lastSync }}</span>
        <button @click="sync" :disabled="syncing">
          <span v-if="syncing" class="spinner"></span>{{ syncing ? '同步中…' : '同步市场数据' }}
        </button>
      </div>

      <div v-if="error" class="error-banner">{{ error }}</div>

      <div v-if="loading" class="muted"><span class="spinner"></span>加载中…</div>
      <div v-else-if="rows.length === 0" class="muted">
        暂无数据{{ tab === 'scan' ? '——先在「全部市场」中对市场运行 AI 定价' : '，点击「同步市场数据」开始' }}。
      </div>

      <table v-else>
        <thead>
          <tr>
            <th style="width:44%">市场问题</th>
            <th class="num">市场价 (Yes)</th>
            <th class="num">AI 估计</th>
            <th class="num">偏差</th>
            <th class="num">置信度</th>
            <th class="num">成交量</th>
            <th>截止</th>
          </tr>
        </thead>
        <tbody>
          <tr v-for="m in rows" :key="m.id">
            <td>
              <RouterLink :to="`/markets/${m.id}`">{{ m.question }}</RouterLink>
              <span v-if="m.in_vertical" class="badge blue" style="margin-left:6px">垂类</span>
            </td>
            <td class="num">{{ fmtPct(m.yes_price) }}</td>
            <td class="num">{{ fmtPct(m.ai_probability) }}</td>
            <td class="num"><EdgeBadge :edge="m.edge" /></td>
            <td class="num">{{ fmtPct(m.ai_confidence, 0) }}</td>
            <td class="num">{{ fmtNum(m.volume) }}</td>
            <td class="muted" style="white-space:nowrap">{{ fmtDate(m.end_date).split(' ')[0] || '—' }}</td>
          </tr>
        </tbody>
      </table>
    </div>
  </div>
</template>

<style scoped>
button.ghost.active { border-color: var(--accent); color: var(--accent); }
</style>
