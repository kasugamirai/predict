<script setup>
import { RouterLink, RouterView } from 'vue-router'
</script>

<template>
  <header class="nav">
    <div class="nav-inner">
      <div class="brand">
        <span class="logo">◮</span>
        AI 预测研究引擎
      </div>
      <nav>
        <RouterLink to="/">偏差扫描</RouterLink>
        <RouterLink to="/judgments">判断日志</RouterLink>
        <RouterLink to="/calibration">校准库</RouterLink>
      </nav>
    </div>
  </header>
  <main class="container">
    <RouterView />
  </main>
</template>

<style scoped>
.nav {
  position: sticky;
  top: 0;
  z-index: 10;
  background: rgba(10, 14, 28, 0.55);
  border-bottom: 1px solid var(--glass-border);
  backdrop-filter: blur(20px) saturate(150%);
  -webkit-backdrop-filter: blur(20px) saturate(150%);
}
.nav-inner {
  max-width: 1180px;
  margin: 0 auto;
  padding: 14px 20px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 16px;
  flex-wrap: wrap;
}
.brand {
  font-weight: 650;
  font-size: 15.5px;
  letter-spacing: 0.3px;
  display: flex;
  align-items: center;
  gap: 9px;
}
.logo {
  font-size: 18px;
  background: linear-gradient(135deg, #6ea8ff, #8b7cff);
  -webkit-background-clip: text;
  background-clip: text;
  -webkit-text-fill-color: transparent;
}
nav { display: flex; gap: 6px; }
nav a {
  color: var(--muted);
  font-size: 13.5px;
  padding: 6px 14px;
  border-radius: 999px;
  border: 1px solid transparent;
}
nav a:hover { text-decoration: none; color: var(--text); }
nav a.router-link-active {
  color: var(--text);
  font-weight: 500;
  background: var(--glass-strong);
  border-color: var(--glass-border);
}
</style>
