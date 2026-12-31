/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

#include "gfxPlatformPlan9.h"

#include "SoftwareVsyncSource.h"
#include "gfxFT2FontList.h"
#include "gfxImageSurface.h"
#include "gfxTextRun.h"
#include "mozilla/gfx/2D.h"
#include "nsUnicodeProperties.h"

using namespace mozilla;
using namespace mozilla::gfx;

static FT_Library sFreeType;

gfxPlatformPlan9::gfxPlatformPlan9() {
  InitBackendPrefs(GetBackendPrefs());
  sFreeType = Factory::NewFTLibrary();
  MOZ_RELEASE_ASSERT(sFreeType);
  Factory::SetFTLibrary(sFreeType);
}

gfxPlatformPlan9::~gfxPlatformPlan9() {
  Factory::ReleaseFTLibrary(sFreeType);
  sFreeType = nullptr;
}

already_AddRefed<gfxASurface> gfxPlatformPlan9::CreateOffscreenSurface(
    const IntSize& aSize, gfxImageFormat aFormat) {
  if (!Factory::AllowedSurfaceSize(aSize)) {
    return nullptr;
  }
  return MakeAndAddRef<gfxImageSurface>(aSize, aFormat);
}

bool gfxPlatformPlan9::CreatePlatformFontList() {
  return gfxPlatformFontList::Initialize(new gfxFT2FontList);
}

void gfxPlatformPlan9::ReadSystemFontList(dom::SystemFontList* aFontList) {
  gfxFT2FontList::PlatformFontList()->ReadSystemFontList(aFontList);
}

void gfxPlatformPlan9::GetCommonFallbackFonts(
    uint32_t aCh, Script, FontPresentation aPresentation,
    nsTArray<const char*>& aFontList) {
  if (PrefersColor(aPresentation)) {
    aFontList.AppendElement("Twemoji Mozilla");
    aFontList.AppendElement("Noto Color Emoji");
  }
  aFontList.AppendElement("DejaVu Sans");
  aFontList.AppendElement("DejaVu Serif");
  aFontList.AppendElement("Noto Sans Symbols");
  if (aCh >= 0x2e80) {
    aFontList.AppendElement("Noto Sans CJK JP");
    aFontList.AppendElement("Droid Sans Fallback");
  }
}

already_AddRefed<VsyncSource>
gfxPlatformPlan9::CreateGlobalHardwareVsyncSource() {
  return MakeAndAddRef<SoftwareVsyncSource>(
      TimeDuration::FromMilliseconds(1000.0 / 60));
}
