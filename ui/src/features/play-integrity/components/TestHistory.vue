<script setup lang="ts">
import { computed, onScopeDispose, reactive, ref } from "vue"
import { useQuery, useQueryClient } from "@tanstack/vue-query"
import { useI18n } from "vue-i18n"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Textarea } from "@/components/ui/textarea"
import { Field, FieldLabel } from "@/components/ui/field"
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select"
import QueryState from "@/core/components/QueryState.vue"
import ConfirmDialog from "@/core/components/ConfirmDialog.vue"
import { useCopy } from "@/core/links"
import { notifyError, notifySuccess } from "@/core/notify"
import { libraryApi } from "../library-api"
import type { RecordOrigin, ReportedResult, RequestContext } from "../library-api"
import { useIntegrityI18n } from "../i18n"
import SettingDetails from "./SettingDetails.vue"
import HistoryComparison from "./HistoryComparison.vue"
import RecordOriginFields from "./RecordOriginFields.vue"
import DeviceEvidence from "./DeviceEvidence.vue"
import { diagnosticExport } from "../record-export"
import {
  optionalLabelReason,
  recordFailure,
  recordSource,
  reportLabelList,
} from "../record-presentation"
const props = defineProps<{ revision?: string }>()
const { t } = useIntegrityI18n()
const global = useI18n()
const copy = useCopy()
const client = useQueryClient()
const historyKey = ["play-integrity.records"] as const
const history = useQuery({ queryKey: historyKey, queryFn: libraryApi.records })
const unknownOrigin: RecordOrigin = {
  target: "unknown",
  profile_type: "unknown",
  optional_labels: "unknown",
}
const origin = ref<RecordOrigin>({ ...unknownOrigin })
const importOrigin = ref<RecordOrigin>({ ...unknownOrigin })
const importInstallation = ref("")
const form = reactive({
  app: "",
  version: "",
  note: "",
  installation_source: "",
  source: "manual" as "manual" | "play_store",
  basic: "unknown" as ReportedResult,
  device: "unknown" as ReportedResult,
  strong: "unknown" as ReportedResult,
  requestMode: "unknown" as RequestContext["mode"],
  provider: "unknown" as RequestContext["provider"],
  apiError: "",
  apiStage: "unknown" as "unknown" | "provider" | "token",
  httpStatus: "",
  httpStage: "google_decode" as "google_decode" | "app_check" | "app_backend",
  requestTime: "",
})
const hasFailure = computed(() => !!(form.apiError.trim() || form.httpStatus.trim()))
const records = computed(() =>
  (history.data.value?.records ?? []).map((record) => ({
    record,
    failure: recordFailure(record),
    explanation: optionalLabelReason(record),
    labels: record.report ? reportLabelList(record.report, t("history.contextUnknown")) : [],
  })),
)
const time = (value: number) => new Date(value).toLocaleString(global.locale.value)
const busy = ref(false),
  confirm = ref(false)
const report = ref("")
let disposed = false
onScopeDispose(() => {
  disposed = true
})
async function publishHistory(updated: Awaited<ReturnType<typeof libraryApi.records>>) {
  if (!disposed) await client.cancelQueries({ queryKey: historyKey, exact: true })
  if (disposed) await client.invalidateQueries({ queryKey: historyKey, exact: true })
  else client.setQueryData(historyKey, updated)
  notifySuccess(t("history.saved"))
}
async function importReport() {
  if (busy.value || !props.revision) return
  const draft = report.value
  const origin = importOrigin.value
  const installation = importInstallation.value
  busy.value = true
  try {
    if (new TextEncoder().encode(draft).length > 65536) throw new Error(t("fileLimit"))
    let payload: unknown
    try {
      payload = JSON.parse(draft)
    } catch {
      throw new Error(t("history.invalidReportJson"))
    }
    const updated = await libraryApi.importRecord(payload, props.revision, installation, origin)
    if (
      report.value === draft &&
      importOrigin.value === origin &&
      importInstallation.value === installation
    ) {
      report.value = ""
      importOrigin.value = { ...unknownOrigin }
      importInstallation.value = ""
    }
    await publishHistory(updated)
  } catch (error) {
    notifyError(error)
  } finally {
    busy.value = false
  }
}
async function work(clear = false) {
  if (busy.value) return
  busy.value = true
  try {
    if (clear) await publishHistory(await libraryApi.clearRecords())
    else {
      const revision = props.revision
      if (!revision) return
      const {
        requestMode,
        provider,
        apiError,
        apiStage,
        httpStatus,
        httpStage,
        requestTime,
        ...fields
      } = form
      const rawError = apiError.trim()
      const error = rawError ? Number(rawError) : null
      if (
        error !== null &&
        (!/^-?\d+$/.test(rawError) || error === 0 || error < -2147483648 || error > 2147483647)
      )
        throw new Error(t("history.invalidApiError"))
      const rawStatus = httpStatus.trim()
      const status = rawStatus ? Number(rawStatus) : null
      if (status !== null && (!/^[45]\d{2}$/.test(rawStatus) || error !== null))
        throw new Error(t("evidence.invalidHttp"))
      const updated = await libraryApi.saveRecord({
        ...fields,
        ...origin.value,
        ...(fields.source === "play_store" ? { optional_labels: "both" } : {}),
        ...(hasFailure.value ? { basic: "unknown", device: "unknown", strong: "unknown" } : {}),
        revision,
        request: {
          mode: requestMode,
          provider: requestMode === "standard" ? provider : "unknown",
          api_error: error,
          ...(status !== null ? { http_status: status, failure_stage: httpStage } : {}),
          ...(error !== null &&
          (apiStage === "token" || (requestMode === "standard" && apiStage === "provider"))
            ? { failure_stage: apiStage }
            : {}),
          timestamp_ms: requestTime ? Date.parse(requestTime) : null,
        },
      })
      await publishHistory(updated)
    }
  } catch (error) {
    notifyError(error)
  } finally {
    busy.value = false
  }
}
</script>
<template>
  <div class="flex flex-col gap-4">
    <p class="text-muted-foreground text-sm">{{ t("history.help") }}</p>
    <SettingDetails :title="t('history.import')">
      <p class="text-muted-foreground mb-3 text-sm">{{ t("history.importHelp") }}</p>
      <Textarea
        v-model="report"
        dir="ltr"
        spellcheck="false"
        autocapitalize="off"
        :aria-label="t('history.report')"
        class="min-h-36 font-mono text-xs"
      />
      <div class="mt-3 flex flex-col gap-3">
        <RecordOriginFields v-model="importOrigin" prefix="pif-import" />
        <Field>
          <FieldLabel for="pif-import-source">{{ t("history.installationSource") }}</FieldLabel>
          <Input id="pif-import-source" v-model="importInstallation" maxlength="80" />
        </Field>
      </div>
      <Button class="mt-3" :disabled="busy || !revision || !report.trim()" @click="importReport">{{
        t("history.import")
      }}</Button>
    </SettingDetails>
    <SettingDetails :title="t('history.add')">
      <div class="flex flex-col gap-4">
        <Field>
          <FieldLabel for="pif-evidence-source">{{ t("evidence.source") }}</FieldLabel>
          <Select v-model="form.source">
            <SelectTrigger id="pif-evidence-source" class="w-full"><SelectValue /></SelectTrigger>
            <SelectContent>
              <SelectItem value="manual">{{ t("evidence.sources.manual") }}</SelectItem>
              <SelectItem value="play_store">{{ t("evidence.sources.play_store") }}</SelectItem>
            </SelectContent>
          </Select>
        </Field>
        <RecordOriginFields
          v-model="origin"
          prefix="pif-manual"
          :store="form.source === 'play_store'"
        />
        <div class="grid gap-4 sm:grid-cols-2">
          <Field
            ><FieldLabel for="pif-test-app">{{ t("history.app") }}</FieldLabel
            ><Input id="pif-test-app" v-model="form.app" maxlength="80"
          /></Field>
          <Field
            ><FieldLabel for="pif-test-version">{{ t("history.version") }}</FieldLabel
            ><Input id="pif-test-version" v-model="form.version" maxlength="40"
          /></Field>
        </div>
        <div class="grid gap-4 sm:grid-cols-2">
          <Field>
            <FieldLabel for="pif-request-mode">{{ t("history.requestMode") }}</FieldLabel>
            <Select v-model="form.requestMode">
              <SelectTrigger id="pif-request-mode" class="w-full"><SelectValue /></SelectTrigger>
              <SelectContent>
                <SelectItem value="unknown">{{ t("history.contextUnknown") }}</SelectItem>
                <SelectItem value="classic">Classic</SelectItem>
                <SelectItem value="standard">Standard</SelectItem>
              </SelectContent>
            </Select>
          </Field>
          <Field v-if="form.requestMode === 'standard'">
            <FieldLabel for="pif-provider-state">{{ t("history.providerState") }}</FieldLabel>
            <Select v-model="form.provider">
              <SelectTrigger id="pif-provider-state" class="w-full"><SelectValue /></SelectTrigger>
              <SelectContent>
                <SelectItem
                  v-for="state in ['unknown', 'prepared', 'reused'] as const"
                  :key="state"
                  :value="state"
                >
                  {{
                    state === "unknown"
                      ? t("history.contextUnknown")
                      : t(`history.provider.${state}`)
                  }}
                </SelectItem>
              </SelectContent>
            </Select>
          </Field>
        </div>
        <Field>
          <FieldLabel for="pif-api-error">{{ t("history.apiError") }}</FieldLabel>
          <Input
            id="pif-api-error"
            v-model="form.apiError"
            maxlength="11"
            :disabled="!!form.httpStatus.trim()"
          />
        </Field>
        <Field v-if="form.apiError.trim()">
          <FieldLabel for="pif-api-stage">{{ t("evidence.stage") }}</FieldLabel>
          <Select v-model="form.apiStage">
            <SelectTrigger id="pif-api-stage" class="w-full"><SelectValue /></SelectTrigger>
            <SelectContent>
              <SelectItem value="unknown">{{ t("evidence.stages.unknown") }}</SelectItem>
              <SelectItem value="provider" :disabled="form.requestMode !== 'standard'">{{
                t("evidence.stages.provider")
              }}</SelectItem>
              <SelectItem value="token">{{ t("evidence.stages.token") }}</SelectItem>
            </SelectContent>
          </Select>
        </Field>
        <div class="grid gap-4 sm:grid-cols-2">
          <Field>
            <FieldLabel for="pif-http-error">{{ t("evidence.httpStatus") }}</FieldLabel>
            <Input
              id="pif-http-error"
              v-model="form.httpStatus"
              maxlength="3"
              :disabled="!!form.apiError.trim()"
            />
          </Field>
          <Field v-if="form.httpStatus.trim()">
            <FieldLabel for="pif-http-stage">{{ t("evidence.stage") }}</FieldLabel>
            <Select v-model="form.httpStage">
              <SelectTrigger id="pif-http-stage" class="w-full"><SelectValue /></SelectTrigger>
              <SelectContent>
                <SelectItem
                  v-for="stage in ['google_decode', 'app_check', 'app_backend'] as const"
                  :key="stage"
                  :value="stage"
                >
                  {{ t(`evidence.stages.${stage}`) }}
                </SelectItem>
              </SelectContent>
            </Select>
          </Field>
        </div>
        <Field>
          <FieldLabel for="pif-request-time">{{ t("history.requestTime") }}</FieldLabel>
          <Input id="pif-request-time" v-model="form.requestTime" type="datetime-local" />
        </Field>
        <div class="grid gap-4 sm:grid-cols-3">
          <Field v-for="key in ['basic', 'device', 'strong'] as const" :key="key">
            <FieldLabel :for="`pif-test-${key}`">{{
              { basic: "Basic", device: "Device", strong: "Strong" }[key]
            }}</FieldLabel>
            <Select v-model="form[key]" :disabled="hasFailure"
              ><SelectTrigger :id="`pif-test-${key}`" class="w-full"><SelectValue /></SelectTrigger
              ><SelectContent
                ><SelectItem
                  v-for="value in ['unknown', 'pass', 'fail', 'omitted'] as const"
                  :key="value"
                  :value="value"
                  >{{ t(`history.${value}`) }}</SelectItem
                ></SelectContent
              ></Select
            >
          </Field>
        </div>
        <Field
          ><FieldLabel for="pif-test-source">{{ t("history.installationSource") }}</FieldLabel
          ><Input id="pif-test-source" v-model="form.installation_source" maxlength="80"
        /></Field>
        <Field
          ><FieldLabel for="pif-test-note">{{ t("history.note") }}</FieldLabel
          ><Input id="pif-test-note" v-model="form.note" maxlength="240"
        /></Field>
        <Button
          class="self-start"
          :disabled="busy || !form.app.trim() || !revision"
          @click="work()"
          >{{ t("history.save") }}</Button
        >
      </div>
    </SettingDetails>
    <QueryState
      :loading="history.isPending.value"
      :error="history.error.value"
      @retry="history.refetch()"
    >
      <p v-if="!history.data.value?.records.length" class="text-muted-foreground text-sm">
        {{ t("history.empty") }}
      </p>
      <HistoryComparison
        v-if="history.data.value && history.data.value.records.length >= 2"
        :records="history.data.value.records"
        :locale="global.locale.value"
      />
      <article
        v-for="{ record, failure, explanation, labels } in records"
        :key="record.id"
        class="rounded-xl border p-3 text-sm"
      >
        <p class="font-medium break-words">{{ record.app }} {{ record.version }}</p>
        <p class="text-muted-foreground mt-1 text-xs">
          {{ t(`evidence.sources.${recordSource(record)}`) }} · {{ t("evidence.savedTime") }} ·
          {{ time(record.created * 1000) }}
        </p>
        <p v-if="failure" class="mt-2">
          {{ t(`evidence.stages.${failure.stage}`) }} · {{ failure.code }} ·
          {{ t("evidence.noVerdict") }}
          <span v-if="failure.meaning"> · {{ t(`evidence.explanations.${failure.meaning}`) }}</span>
        </p>
        <p v-else class="mt-2">
          {{
            ["Basic", "Device", "Strong"]
              .map(
                (label, index) => `${label}: ${t(`history.${record.results[index] ?? "unknown"}`)}`,
              )
              .join(" · ")
          }}
        </p>
        <p v-if="record.report" class="text-muted-foreground mt-2 text-xs">
          {{ t("history.importContext") }}
        </p>
        <p v-if="record.report?.testing_response === true" class="mt-2 font-medium">
          {{ t("evidence.testResponse") }}
        </p>
        <p v-if="record.report?.label_state || labels.length" class="mt-2">
          <span v-if="record.report?.label_state"
            >{{ t(`evidence.labels.${record.report.label_state}`)
            }}{{ labels.length ? " · " : "" }}</span
          >{{ labels.join(", ") }}
        </p>
        <p v-if="explanation" class="mt-2">{{ t(`evidence.explanations.${explanation}`) }}</p>
        <p class="text-muted-foreground mt-2 break-words">
          {{ record.model }} · {{ t(record.enabled ? "on" : "off") }} ·
          {{ t(record.mode === "full" ? "full" : "scriptsOnly") }}
        </p>
        <SettingDetails :title="t('history.context')">
          <p class="text-muted-foreground mb-2">{{ t("evidence.requestEnvironmentUnknown") }}</p>
          <p class="mb-2">
            {{ t("evidence.snapshotTime") }} ·
            {{
              record.environment?.captured_at == null
                ? t("history.contextUnknown")
                : time(record.environment.captured_at * 1000)
            }}
          </p>
          <p
            v-for="key in ['target', 'profile_type', 'optional_labels'] as const"
            :key="key"
            class="mb-2"
          >
            {{ t(`evidence.origin.${key}`) }} ·
            {{
              record[key] && record[key] !== "unknown"
                ? t(`evidence.values.${record[key]}`)
                : t("history.contextUnknown")
            }}
          </p>
          <p v-if="record.request" class="mb-2">
            {{ t("history.requestMode") }} ·
            {{
              { classic: "Classic", standard: "Standard", unknown: t("history.contextUnknown") }[
                record.request.mode
              ]
            }}
          </p>
          <p v-if="record.request?.timestamp_ms" class="mb-2">
            {{ t("history.requestTime") }} ·
            {{ time(record.request.timestamp_ms) }}
          </p>
          <p v-if="record.request?.mode === 'standard'" class="mb-2">
            {{ t("history.providerState") }} ·
            {{
              record.request.provider === "unknown"
                ? t("history.contextUnknown")
                : t(`history.provider.${record.request.provider}`)
            }}
          </p>
          <p class="font-mono text-xs break-all">{{ record.revision }}</p>
          <p class="mt-2 font-mono text-xs break-all">{{ record.fingerprint }}</p>
          <p v-if="record.note" class="mt-2 break-words">{{ record.note }}</p>
          <p v-if="record.environment" class="mt-2 break-words">
            SDK {{ record.environment.system_sdk ?? "—" }} · GMS
            {{ record.environment.gms_version ?? "—" }} · Play
            {{ record.environment.store_version ?? "—" }}
          </p>
          <SettingDetails
            v-if="record.environment?.device"
            :title="t('evidence.deviceTitle')"
            class="mt-2"
          >
            <DeviceEvidence :evidence="record.environment.device" />
          </SettingDetails>
          <div v-if="record.environment?.processes?.length" class="mt-2 space-y-1">
            <p>{{ t("history.processReadbacks") }}</p>
            <p
              v-for="snapshot in record.environment.processes"
              :key="snapshot.pid"
              dir="ltr"
              class="text-muted-foreground font-mono text-xs break-all"
            >
              {{ snapshot.process }} · PID {{ snapshot.pid }} · SDK {{ snapshot.sdk ?? "—" }} ·
              {{ snapshot.fingerprint ?? "—" }}
              <span v-if="snapshot.observed_at"> · {{ time(snapshot.observed_at * 1000) }}</span>
              <span v-if="snapshot.revision"> · {{ snapshot.revision.slice(0, 8) }}</span>
            </p>
          </div>
          <p v-if="record.installation_source" class="mt-2 break-words">
            {{ t("history.installationSource") }}: {{ record.installation_source }}
          </p>
          <p v-if="record.report" class="mt-2 break-words">
            {{ record.report.licensing ?? "—" }} · {{ record.report.recognition ?? "—" }} · SDK
            {{ record.report.sdk ?? "—" }}
          </p>
          <p v-if="record.report" class="mt-2 text-sm">{{ t("history.unverified") }}</p>
        </SettingDetails>
        <Button
          variant="outline"
          class="mt-2 whitespace-normal"
          @click="copy(JSON.stringify(diagnosticExport(record), null, 2))"
          >{{ t("history.copyDiagnostic") }}</Button
        >
      </article>
    </QueryState>
    <Button
      v-if="history.error.value || history.data.value?.records.length"
      variant="ghost"
      class="self-start"
      :disabled="busy"
      @click="confirm = true"
      >{{ t("history.clear") }}</Button
    >
    <ConfirmDialog
      v-model:open="confirm"
      :title="t('history.clear')"
      :description="t('history.clearHelp')"
      :confirm-label="global.t('core.actions.remove')"
      destructive
      @confirm="work(true)"
    />
  </div>
</template>
