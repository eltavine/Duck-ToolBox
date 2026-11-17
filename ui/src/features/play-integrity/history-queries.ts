import { queryOptions, type QueryClient } from "@tanstack/vue-query"
import { defineStore } from "pinia"
import { ref } from "vue"
import { libraryApi } from "./library-api"

export const historyQuery = queryOptions({
  queryKey: ["play-integrity.records"],
  queryFn: libraryApi.records,
})

export const useHistoryWrites = defineStore("play-integrity-history-writes", () => {
  const busy = ref(false)

  async function write(
    client: QueryClient,
    operation: () => ReturnType<typeof libraryApi.records>,
  ) {
    if (busy.value) return false
    busy.value = true
    try {
      const updated = await operation()
      await client.cancelQueries({ queryKey: historyQuery.queryKey, exact: true })
      client.setQueryData(historyQuery.queryKey, updated)
      return true
    } finally {
      busy.value = false
    }
  }

  return { busy, write }
})
