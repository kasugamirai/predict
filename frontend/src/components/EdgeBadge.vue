<script setup>
import { computed } from 'vue'

const props = defineProps({ edge: { type: Number, default: null } })

const text = computed(() => {
  if (props.edge === null || props.edge === undefined) return '—'
  const v = props.edge * 100
  return (v > 0 ? '+' : '') + v.toFixed(1) + 'pp'
})
const cls = computed(() => {
  if (props.edge === null || props.edge === undefined) return ''
  if (Math.abs(props.edge) < 0.03) return ''
  return props.edge > 0 ? 'green' : 'red'
})
</script>

<template>
  <span class="badge" :class="cls" :title="'AI 估计 − 市场价（正 = AI 认为市场低估了 Yes）'">{{ text }}</span>
</template>
