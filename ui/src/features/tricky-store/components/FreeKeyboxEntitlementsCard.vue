<script setup lang="ts">
import { useMutation, useQueryClient } from "@tanstack/vue-query"
import { ReceiptText, Ticket } from "@lucide/vue"
import { ref } from "vue"

import { Button } from "@/components/ui/button"
import { Field, FieldDescription, FieldLabel } from "@/components/ui/field"
import { Input } from "@/components/ui/input"
import { Spinner } from "@/components/ui/spinner"
import SectionCard from "@/core/components/SectionCard.vue"
import { isDuckError } from "@/core/duckd"
import { notifySuccess } from "@/core/notify"

import { freeKeyboxApi } from "../freekeybox-api"
import { useTrickyI18n } from "../i18n"
import { FREEKEYBOX_STATUS_KEY } from "../queries"

const { t } = useTrickyI18n()
const client = useQueryClient()

const cardCode = ref("")
const orderNumber = ref("")

function syncStatusOnAuthError(error: unknown) {
  if (
    isDuckError(error) &&
    (error.code === "freekeybox_token_expired" ||
      error.code === "freekeybox_not_signed_in" ||
      error.code === "freekeybox_unauthenticated")
  ) {
    void client.invalidateQueries({ queryKey: FREEKEYBOX_STATUS_KEY })
  }
}

const redeemCard = useMutation({
  mutationFn: (code: string) => freeKeyboxApi.redeem(code),
  onSettled: (_data, error) => {
    if (error) syncStatusOnAuthError(error)
  },
  onSuccess: (result) => {
    cardCode.value = ""
    const detail =
      result.uses_granted > 0
        ? t("freekeybox.grantedUses", { plan: result.plan_name, count: result.uses_granted })
        : t("freekeybox.grantedPlan", { plan: result.plan_name })
    notifySuccess(t("freekeybox.redeemSuccess"), detail)
    void client.invalidateQueries({ queryKey: FREEKEYBOX_STATUS_KEY })
  },
})

const claimOrder = useMutation({
  mutationFn: (order: string) => freeKeyboxApi.claimOrder(order),
  onSettled: (_data, error) => {
    if (error) syncStatusOnAuthError(error)
  },
  onSuccess: (result) => {
    orderNumber.value = ""
    const detail =
      result.uses_granted > 0
        ? t("freekeybox.grantedUses", { plan: result.plan_name, count: result.uses_granted })
        : t("freekeybox.grantedPlan", { plan: result.plan_name })
    notifySuccess(t("freekeybox.claimSuccess"), detail)
    void client.invalidateQueries({ queryKey: FREEKEYBOX_STATUS_KEY })
  },
})

function submitCard() {
  if (!cardCode.value.trim()) return
  redeemCard.mutate(cardCode.value.trim())
}

function submitOrder() {
  if (!orderNumber.value.trim()) return
  claimOrder.mutate(orderNumber.value.trim())
}
</script>

<template>
  <SectionCard :title="t('freekeybox.entitlements')">
    <div class="flex flex-col gap-5">
      <form class="flex flex-col gap-3" @submit.prevent="submitCard">
        <Field>
          <FieldLabel for="freekeybox-card-code">{{ t("freekeybox.cardCodeLabel") }}</FieldLabel>
          <div class="flex flex-wrap gap-2">
            <Input
              id="freekeybox-card-code"
              v-model="cardCode"
              dir="ltr"
              :maxlength="512"
              autocomplete="off"
              autocapitalize="off"
              spellcheck="false"
              :placeholder="t('freekeybox.cardCodePlaceholder')"
              class="min-w-0 flex-1 font-mono text-sm"
            />
            <Button
              type="submit"
              variant="secondary"
              :disabled="!cardCode.trim() || redeemCard.isPending.value"
            >
              <Spinner v-if="redeemCard.isPending.value" />
              <Ticket v-else />
              {{ t("freekeybox.redeemCard") }}
            </Button>
          </div>
          <FieldDescription>{{ t("freekeybox.cardCodeHint") }}</FieldDescription>
        </Field>
      </form>

      <form class="border-border flex flex-col gap-3 border-t pt-4" @submit.prevent="submitOrder">
        <Field>
          <FieldLabel for="freekeybox-order-number">{{
            t("freekeybox.orderNumberLabel")
          }}</FieldLabel>
          <div class="flex flex-wrap gap-2">
            <Input
              id="freekeybox-order-number"
              v-model="orderNumber"
              dir="ltr"
              :maxlength="64"
              autocomplete="off"
              autocapitalize="off"
              spellcheck="false"
              :placeholder="t('freekeybox.orderNumberPlaceholder')"
              class="min-w-0 flex-1 font-mono text-sm"
            />
            <Button
              type="submit"
              variant="secondary"
              :disabled="!orderNumber.trim() || claimOrder.isPending.value"
            >
              <Spinner v-if="claimOrder.isPending.value" />
              <ReceiptText v-else />
              {{ t("freekeybox.claimOrder") }}
            </Button>
          </div>
          <FieldDescription>{{ t("freekeybox.orderNumberHint") }}</FieldDescription>
        </Field>
      </form>
    </div>
  </SectionCard>
</template>
