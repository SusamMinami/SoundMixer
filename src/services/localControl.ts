import { emit, listen } from '@tauri-apps/api/event'
import { onUnmounted } from 'vue'
import type { Router } from 'vue-router'

type Request = { method: string; params: Record<string, string> & { confirm_low_volume?: boolean }; reply: string; expires: number }
type Handler = (params: Request['params']) => unknown
const handlers = new Map<string, Handler>()

// Bind only commands supported by the mounted page. No synthetic DOM clicks.
export function useLocalControl(commands: Record<string, Handler>) {
  for (const [key, handler] of Object.entries(commands)) handlers.set(key, handler)
  onUnmounted(() => {
    for (const [key, handler] of Object.entries(commands)) {
      if (handlers.get(key) === handler) handlers.delete(key)
    }
  })
}

export async function installLocalControl(router: Router) {
  let changing = false
  await listen<Request>('soundmixer-control', async ({ payload }) => {
    const { method, params, reply, expires } = payload
    if (!/^soundmixer-reply-[0-9a-f-]{36}$/.test(reply)) return
    const route = router.currentRoute.value
    const run = async () => {
      if (Date.now() > expires) throw new Error('控制请求已过期')
      if (method === 'measure.status' || method === 'status') {
        const measurement = {
          page: route.path, device: route.query.hdmi ?? null,
          ...((handlers.get('measure.status')?.(params) ?? {}) as object),
        }
        return method === 'status' ? { measurement, panel: handlers.get('panel')?.(params) ?? null } : measurement
      }
      if (changing) throw new Error('正在执行另一条控制命令')
      changing = true
      try {
        if (method === 'measure.finish') {
          if (!route.query.hdmi || !['/connect', '/hdmi-50'].includes(route.path))
            throw new Error('当前没有 HDMI 测量')
          if (await router.push('/') || router.currentRoute.value.path !== '/')
            throw new Error('测量中不能退出')
          return { page: '/' }
        }
        if (method === 'measure.pair') {
          if (route.path === '/connect' && route.query.hdmi === params.device) return { page: route.path, device: params.device }
          if (route.path !== '/') throw new Error('请先结束当前操作并返回首页')
          const failure = await router.push({ path: '/connect', query: { hdmi: params.device } })
          if (failure || router.currentRoute.value.path !== '/connect') throw new Error('无法打开配对页面')
          return { page: '/connect', device: params.device }
        }
        const handler = handlers.get(method)
        if (!handler) throw new Error('当前页面不支持此操作，请先查询 status')
        return await handler(params)
      } finally {
        changing = false
      }
    }
    try {
      await emit(reply, { result: await run() })
    } catch (error) {
      await emit(reply, { error: error instanceof Error ? error.message : String(error) })
    }
  })
}
