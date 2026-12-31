/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

#ifndef widget_plan9_gfxPlatformPlan9_h
#define widget_plan9_gfxPlatformPlan9_h

#include "gfxPlatform.h"

// Draws everything in memory. Fonts are files that FreeType reads.
class gfxPlatformPlan9 final : public gfxPlatform {
 public:
  gfxPlatformPlan9();
  ~gfxPlatformPlan9() override;

  static gfxPlatformPlan9* GetPlatform() {
    return static_cast<gfxPlatformPlan9*>(gfxPlatform::GetPlatform());
  }

  already_AddRefed<gfxASurface> CreateOffscreenSurface(
      const IntSize& aSize, gfxImageFormat aFormat) override;
  gfxImageFormat GetOffscreenFormat() override {
    return mozilla::gfx::SurfaceFormat::X8R8G8B8_UINT32;
  }
  bool CreatePlatformFontList() override;
  void ReadSystemFontList(mozilla::dom::SystemFontList*) override;
  void GetCommonFallbackFonts(uint32_t aCh, Script aRunScript,
                              FontPresentation aPresentation,
                              nsTArray<const char*>& aFontList) override;
  already_AddRefed<mozilla::gfx::VsyncSource> CreateGlobalHardwareVsyncSource()
      override;
  bool SupportsApzWheelInput() const override { return true; }
  static bool CheckVariationFontSupport() { return true; }

 protected:
  bool AccelerateLayersByDefault() override { return false; }
};

#endif
