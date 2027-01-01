/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

#ifndef widget_plan9_GfxInfo_h
#define widget_plan9_GfxInfo_h

#include "GfxDriverInfo.h"
#include "GfxInfoBase.h"

namespace mozilla::widget {

// There is no graphics driver to tell anything about: everything is drawn by
// the processor.
class GfxInfo final : public GfxInfoBase {
#define NOTHING(name, type)                    \
  NS_IMETHOD name(type) override {             \
    return NS_ERROR_NOT_IMPLEMENTED;           \
  }
#define EMPTY(name)                            \
  NS_IMETHOD name(nsAString& aText) override { \
    aText.Truncate();                          \
    return NS_OK;                              \
  }
 public:
  OperatingSystem GetOperatingSystem() override {
    return OperatingSystem::Linux;
  }
  NOTHING(GetDWriteEnabled, bool*)
  NOTHING(GetHasBattery, bool*)
  NOTHING(GetEmbeddedInFirefoxReality, bool*)
  NOTHING(GetIsGPU2Active, bool*)
  NOTHING(GetDrmRenderDevice, nsACString&)
  NOTHING(GetAdapterRAM, uint32_t*)
  NOTHING(GetAdapterRAM2, uint32_t*)
  NOTHING(GetDWriteVersion, nsAString&)
  NOTHING(GetCleartypeParameters, nsAString&)
  NOTHING(GetTestType, nsAString&)
  EMPTY(GetWindowProtocol)
  EMPTY(GetAdapterDescription)
  EMPTY(GetAdapterDescription2)
  EMPTY(GetAdapterDriver)
  EMPTY(GetAdapterDriver2)
  EMPTY(GetAdapterDriverVendor)
  EMPTY(GetAdapterDriverVendor2)
  EMPTY(GetAdapterDriverVersion)
  EMPTY(GetAdapterDriverVersion2)
  EMPTY(GetAdapterDriverDate)
  EMPTY(GetAdapterDriverDate2)
  EMPTY(GetAdapterVendorID)
  EMPTY(GetAdapterVendorID2)
  EMPTY(GetAdapterDeviceID)
  EMPTY(GetAdapterDeviceID2)
  EMPTY(GetAdapterSubsysID)
  EMPTY(GetAdapterSubsysID2)
#undef NOTHING
#undef EMPTY
  using GfxInfoBase::GetFeatureStatus;
  using GfxInfoBase::GetFeatureSuggestedDriverVersion;

 protected:
  ~GfxInfo() = default;
  nsresult GetFeatureStatusImpl(
      int32_t aFeature, int32_t* aStatus, nsAString& aSuggestedDriverVersion,
      const nsTArray<RefPtr<GfxDriverInfo>>& aDriverInfo,
      nsACString& aFailureId, OperatingSystem* aOS = nullptr) override {
    aSuggestedDriverVersion.SetIsVoid(true);
    if (aOS) {
      *aOS = OperatingSystem::Linux;
    }
    *aStatus = nsIGfxInfo::FEATURE_BLOCKED_DEVICE;
    aFailureId = "FEATURE_FAILURE_NO_GPU"_ns;
    return NS_OK;
  }
  const nsTArray<RefPtr<GfxDriverInfo>>& GetGfxDriverInfo() override {
    return *sDriverInfo;
  }
};

}  // namespace mozilla::widget

#endif
