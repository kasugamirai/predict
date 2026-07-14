<script setup>
import { ref, onMounted } from 'vue'
import { api, fmtDate } from '../api'

const props = defineProps({
  question: { type: String, required: true },
})

const query = ref('')
const sort = ref('latest')
const posts = ref([])
const loading = ref(false)
const error = ref('')
const searched = ref(false)

// Derive search keywords from the market question (drop common question stopwords)
const STOP = new Set([
  'will', 'be', 'the', 'a', 'an', 'of', 'in', 'on', 'at', 'by', 'to', 'for',
  'before', 'after', 'end', 'is', 'are', 'do', 'does', 'have', 'has', 'or',
  'and', 'with', 'world', 'largest', 'company', 'market', 'cap', 'best',
  'win', 'reach', 'hit', 'seen', 'public', 'until', 'during',
])

function deriveQuery(question) {
  const words = question
    .replace(/[?？'’"".,()（）]/g, ' ')
    .split(/\s+/)
    .filter((w) => w && !STOP.has(w.toLowerCase()) && !/^\d{4}$/.test(w) && !/^\$?[\d.]+[TBMK]?$/i.test(w))
  return [...new Set(words)].slice(0, 4).join(' ')
}

async function search() {
  if (!query.value.trim()) return
  loading.value = true
  error.value = ''
  try {
    const r = await api.blueskySearch({ q: query.value.trim(), sort: sort.value, limit: 25 })
    posts.value = r.posts
    searched.value = true
  } catch (e) {
    error.value = e.message
  } finally {
    loading.value = false
  }
}

function switchSort(s) {
  sort.value = s
  search()
}

function relTime(s) {
  if (!s) return ''
  const diff = (Date.now() - new Date(s).getTime()) / 1000
  if (diff < 3600) return Math.max(1, Math.floor(diff / 60)) + ' 分钟前'
  if (diff < 86400) return Math.floor(diff / 3600) + ' 小时前'
  if (diff < 86400 * 30) return Math.floor(diff / 86400) + ' 天前'
  return fmtDate(s).split(' ')[0]
}

onMounted(() => {
  query.value = deriveQuery(props.question)
  if (query.value) search()
})
</script>

<template>
  <div class="panel">
    <div class="toolbar" style="margin-bottom:6px">
      <h2 style="margin:0">Bluesky 信号</h2>
      <div class="spacer"></div>
      <button class="ghost" :class="{ active: sort === 'latest' }" @click="switchSort('latest')">最新</button>
      <button class="ghost" :class="{ active: sort === 'top' }" @click="switchSort('top')">热门</button>
    </div>
    <div class="sub">实时社交讨论流 · 关键词自动提取，可手动调整</div>

    <div class="toolbar">
      <input v-model="query" style="flex:1; min-width:220px" placeholder="搜索关键词…" @keyup.enter="search" />
      <button @click="search" :disabled="loading || !query.trim()">
        <span v-if="loading" class="spinner"></span>搜索
      </button>
    </div>

    <div v-if="error" class="error-banner">{{ error }}</div>
    <div v-else-if="loading && !posts.length" class="muted"><span class="spinner"></span>搜索中…</div>
    <div v-else-if="searched && posts.length === 0" class="muted">没有找到相关讨论，换个关键词试试。</div>

    <div class="posts" v-if="posts.length">
      <div v-for="p in posts" :key="p.uri" class="post">
        <img v-if="p.author.avatar" :src="p.author.avatar" class="avatar" loading="lazy" />
        <div v-else class="avatar placeholder"></div>
        <div class="body">
          <div class="meta">
            <strong>{{ p.author.display_name }}</strong>
            <span class="muted">@{{ p.author.handle }}</span>
            <span class="muted">· {{ relTime(p.created_at) }}</span>
            <div class="spacer"></div>
            <a v-if="p.url" :href="p.url" target="_blank" class="muted" style="font-size:12px">原帖 ↗</a>
          </div>
          <div class="text">{{ p.text }}</div>
          <div class="engagement muted">
            <span>♡ {{ p.likes }}</span>
            <span>⇄ {{ p.reposts }}</span>
            <span>💬 {{ p.replies }}</span>
          </div>
        </div>
      </div>
    </div>
  </div>
</template>

<style scoped>
button.ghost.active { border-color: rgba(110, 168, 255, 0.6); color: var(--accent); }
.posts { display: flex; flex-direction: column; gap: 10px; margin-top: 4px; max-height: 520px; overflow-y: auto; }
.post {
  display: flex;
  gap: 12px;
  padding: 12px 14px;
  border: 1px solid var(--glass-border);
  border-radius: 14px;
  background: rgba(255, 255, 255, 0.04);
  backdrop-filter: blur(12px);
  -webkit-backdrop-filter: blur(12px);
}
.avatar {
  width: 36px; height: 36px;
  border-radius: 50%;
  flex-shrink: 0;
  object-fit: cover;
  border: 1px solid var(--glass-border);
}
.avatar.placeholder { background: linear-gradient(135deg, #5b8cff33, #7c5bff33); }
.body { flex: 1; min-width: 0; }
.meta { display: flex; gap: 6px; align-items: baseline; font-size: 13px; flex-wrap: wrap; }
.meta .spacer { flex: 1; }
.text { font-size: 13px; margin: 4px 0 6px; white-space: pre-wrap; word-break: break-word; }
.engagement { display: flex; gap: 16px; font-size: 12px; }
</style>
