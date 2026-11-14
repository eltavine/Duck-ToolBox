import { queryOptions, useMutation, useQueryClient } from "@tanstack/vue-query"
import { libraryApi } from "./library-api"

export const profileListQuery = queryOptions({
  queryKey: ["play-integrity.profiles"],
  queryFn: libraryApi.profiles,
})

export function useProfileMutation() {
  const client = useQueryClient()
  return useMutation({
    scope: { id: "play-integrity.profiles" },
    mutationFn: (write: () => ReturnType<typeof libraryApi.profiles>) => write(),
    onSuccess: async (updated) => {
      await client.cancelQueries({ queryKey: profileListQuery.queryKey, exact: true })
      client.setQueryData(profileListQuery.queryKey, updated)
    },
  })
}
