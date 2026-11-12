<script setup lang="ts">
import { ref } from "vue"
import { Button } from "@/components/ui/button"
import { Textarea } from "@/components/ui/textarea"
import { useIntegrityI18n } from "../i18n"
import { attestationEvidenceSchema } from "../attestation-evidence"
import type { z } from "zod"

const { t } = useIntegrityI18n()
const input = ref("")
const invalid = ref(false)
const evidence = ref<z.infer<typeof attestationEvidenceSchema>>()
const checkFields = ["chain_signatures", "trust_anchor", "validity", "revocation"] as const
const patchFields = ["os_patch_level", "vendor_patch_level", "boot_patch_level"] as const
const example = JSON.stringify(
  {
    verification_site: "independent",
    checked_at: "2026-11-12T10:00:00Z",
    chain_signatures: "pass",
    trust_anchor: "pass",
    validity: "pass",
    revocation: "not_checked",
  },
  null,
  2,
)

function importEvidence() {
  evidence.value = undefined
  try {
    if (input.value.length > 4096) throw new Error()
    evidence.value = attestationEvidenceSchema.parse(JSON.parse(input.value))
    input.value = ""
    invalid.value = false
  } catch {
    invalid.value = true
  }
}
</script>

<template>
  <div class="space-y-3 text-sm">
    <p class="text-muted-foreground">{{ t("evidence.attestation.help") }}</p>
    <Textarea
      v-model="input"
      :placeholder="example"
      :aria-label="t('evidence.attestation.input')"
      dir="ltr"
      class="min-h-36 font-mono text-xs"
      spellcheck="false"
      autocapitalize="off"
      maxlength="4096"
    />
    <Button variant="outline" :disabled="!input.trim()" @click="importEvidence">{{
      t("evidence.attestation.import")
    }}</Button>
    <p v-if="invalid" role="alert">{{ t("evidence.attestation.invalid") }}</p>
    <dl v-if="evidence" class="grid grid-cols-2 gap-2">
      <dt>{{ t("evidence.attestation.site") }}</dt>
      <dd>{{ t(`evidence.attestation.${evidence.verification_site}`) }}</dd>
      <dt>{{ t("guide.checked") }}</dt>
      <dd>
        <time :datetime="evidence.checked_at" class="break-all" dir="ltr">{{
          evidence.checked_at
        }}</time>
      </dd>
      <template v-for="field in checkFields" :key="field">
        <dt>{{ t(`evidence.attestation.${field}`) }}</dt>
        <dd>{{ t(`evidence.attestation.values.${evidence[field]}`) }}</dd>
      </template>
      <dt>{{ t("evidence.attestation.security_level") }}</dt>
      <dd>{{ evidence.security_level ?? t("history.contextUnknown") }}</dd>
      <dt>{{ t("evidence.attestation.device_locked") }}</dt>
      <dd>
        {{
          t(
            evidence.device_locked == null
              ? "history.contextUnknown"
              : evidence.device_locked
                ? "evidence.yes"
                : "evidence.no",
          )
        }}
      </dd>
      <dt>{{ t("evidence.attestation.verified_boot_state") }}</dt>
      <dd>{{ evidence.verified_boot_state ?? t("history.contextUnknown") }}</dd>
      <template v-for="field in patchFields" :key="field">
        <dt>{{ t(`evidence.attestation.${field}`) }}</dt>
        <dd>{{ evidence[field] ?? t("history.contextUnknown") }}</dd>
      </template>
    </dl>
  </div>
</template>
