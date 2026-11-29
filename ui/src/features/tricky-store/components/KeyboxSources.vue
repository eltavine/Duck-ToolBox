<script setup lang="ts">
import { FileKey, Globe, HardDrive, KeyRound, ShieldQuestion } from "@lucide/vue"
import type { Component } from "vue"
import { computed, ref } from "vue"
import { useRouter } from "vue-router"

import {
  Item,
  ItemActions,
  ItemContent,
  ItemDescription,
  ItemGroup,
  ItemMedia,
  ItemTitle,
} from "@/components/ui/item"
import { Spinner } from "@/components/ui/spinner"
import FilePickerDialog from "@/core/components/FilePickerDialog.vue"
import type { PickedFile } from "@/core/components/FilePickerDialog.vue"
import KeyboxCompatibilityDialog from "@/core/components/KeyboxCompatibilityDialog.vue"
import SectionCard from "@/core/components/SectionCard.vue"

import { trickyStoreApi } from "../api"
import { useTrickyI18n } from "../i18n"
import { useKeyboxInstall } from "../keybox"

const { t } = useTrickyI18n()
const router = useRouter()
const picking = ref(false)

const aosp = useKeyboxInstall(trickyStoreApi.keyboxAosp, {
  success: "ta.prompt_aosp_key_set",
  bundled: true,
})
const unknown = useKeyboxInstall(trickyStoreApi.keyboxGenerate, {
  success: "ta.prompt_unknown_key_set",
  bundled: true,
})
const local = useKeyboxInstall(
  (file: PickedFile) =>
    "path" in file
      ? trickyStoreApi.keyboxInstall(file.path)
      : trickyStoreApi.keyboxImport(file.content),
  { success: "ta.prompt_custom_key_set" },
)

interface Source {
  id: string
  icon: Component
  title: string
  description: string
  busy: () => boolean
  run: () => void
}

const sources = computed<Source[]>(() => [
  {
    id: "budapest-keybox",
    icon: KeyRound,
    title: t("freekeybox.title"),
    description: t("freekeybox.sourceHint"),
    busy: () => false,
    run: () => void router.push("/tricky-store/keybox/budapest-keybox"),
  },
  {
    id: "aosp",
    icon: FileKey,
    title: t("ta.menu_keybox_aosp"),
    description: t("keybox.aospHint"),
    busy: () => aosp.isPending.value,
    run: () => aosp.mutate(undefined),
  },
  {
    id: "unknown",
    icon: ShieldQuestion,
    title: t("ta.menu_keybox_unknown"),
    description: t("keybox.unknownHint"),
    busy: () => unknown.isPending.value,
    run: () => unknown.mutate(undefined),
  },
  {
    id: "local",
    icon: HardDrive,
    title: t("ta.menu_keybox_local"),
    description: t("keybox.localHint"),
    busy: () => local.isPending.value,
    run: () => (picking.value = true),
  },
  {
    id: "repo",
    icon: Globe,
    title: t("ta.menu_keybox_repo"),
    description: t("keybox.repoHint"),
    busy: () => false,
    run: () => void router.push("/tricky-store/keybox/repo"),
  },
])
</script>

<template>
  <SectionCard :title="t('keybox.sources')" plain>
    <ItemGroup>
      <Item v-for="source in sources" :key="source.id" as-child variant="segmented">
        <button
          type="button"
          class="state-layer relative w-full text-start"
          :disabled="source.busy()"
          @click="source.run()"
        >
          <ItemMedia variant="icon"><component :is="source.icon" /></ItemMedia>
          <ItemContent>
            <ItemTitle>{{ source.title }}</ItemTitle>
            <ItemDescription>{{ source.description }}</ItemDescription>
          </ItemContent>
          <ItemActions v-if="source.busy()">
            <Spinner />
          </ItemActions>
        </button>
      </Item>
    </ItemGroup>
    <FilePickerDialog v-model:open="picking" extension="xml" @pick="local.mutate($event)" />
    <KeyboxCompatibilityDialog :confirmation="local.compatibility" />
  </SectionCard>
</template>
