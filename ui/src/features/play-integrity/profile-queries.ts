import { computed } from "vue"
import { queryOptions, useIsMutating, useMutation, useQueryClient } from "@tanstack/vue-query"
import { libraryApi } from "./library-api"

export const profileListQuery = queryOptions({
  queryKey: ["play-integrity.profiles"],
  queryFn: libraryApi.profiles,
})
const profileMutationKey = ["play-integrity.profile-write"] as const
type ProfileWrite = { save: Parameters<typeof libraryApi.saveProfile> } | { remove: string }

export function useProfileMutation() {
  const client = useQueryClient()
  const pending = useIsMutating({ mutationKey: profileMutationKey, exact: true })
  const mutation = useMutation({
    mutationKey: profileMutationKey,
    scope: { id: profileMutationKey[0] },
    mutationFn: (write: ProfileWrite) =>
      "save" in write
        ? libraryApi.saveProfile(...write.save)
        : libraryApi.deleteProfile(write.remove),
    onSuccess: async (updated) => {
      await client.cancelQueries({ queryKey: profileListQuery.queryKey, exact: true })
      client.setQueryData(profileListQuery.queryKey, updated)
    },
  })
  return { write: mutation.mutateAsync, busy: computed(() => pending.value > 0) }
}
