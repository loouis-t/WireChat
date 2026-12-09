import { setZXingModuleOverrides } from 'vue-qrcode-reader'
import wasm from 'zxing-wasm/reader/zxing_reader.wasm?url'

export default defineNuxtPlugin(() => {
  setZXingModuleOverrides({
    locateFile: (path, prefix) => (path.endsWith('.wasm') ? wasm : prefix + path)
  })
})
