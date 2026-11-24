import type { DevicePreset } from "./catalog"

/**
 * Built-in default profile. It is not part of the contributed community
 * catalog; the picker keeps those records untouched while new profiles start
 * from a current Pixel 7 identity.
 */
export const pixel7: DevicePreset = {
  id: "google-pixel-7",
  label: "Google Pixel 7",
  fields: {
    manufacturer: "Google",
    brand: "google",
    model: "Pixel 7",
    marketname: "Pixel 7",
    device: "panther",
    product: "panther",
    name: "panther",
    build_id: "CP4A.261105.040.A1",
    fingerprint: "google/panther/panther:17/CP4A.261105.040.A1/16581829:user/release-keys",
  },
  // Public Build fields that the community preset catalog does not carry.
  extra: {
    hardware: "panther",
    board: "panther",
    soc_manufacturer: "Google",
    soc_model: "GS201",
    display_id: "CP4A.261105.040.A1",
    security_patch: "2026-11-05",
    android_version: "17",
    sdk_int: 37,
  },
  customProperties: {
    "ro.board.platform": "gs201",
  },
}
