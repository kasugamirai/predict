import { createApp } from 'vue'
import { createRouter, createWebHistory } from 'vue-router'
import App from './App.vue'
import ScanView from './views/ScanView.vue'
import MarketView from './views/MarketView.vue'
import JudgmentsView from './views/JudgmentsView.vue'
import CalibrationView from './views/CalibrationView.vue'
import './style.css'

const router = createRouter({
  history: createWebHistory(),
  routes: [
    { path: '/', name: 'scan', component: ScanView },
    { path: '/markets/:id', name: 'market', component: MarketView, props: true },
    { path: '/judgments', name: 'judgments', component: JudgmentsView },
    { path: '/calibration', name: 'calibration', component: CalibrationView },
  ],
})

createApp(App).use(router).mount('#app')
