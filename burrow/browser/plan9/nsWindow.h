/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

#ifndef widget_plan9_nsWindow_h
#define widget_plan9_nsWindow_h

#include "nsIWidget.h"
#include "rio.h"

// Joins Gecko's windows with the layers of the rio crate, which does the work.
class nsWindow final : public nsIWidget {
 public:
  nsWindow();
  NS_INLINE_DECL_REFCOUNTING_INHERITED(nsWindow, nsIWidget)

  // Reads the mouse and the keyboard from now on.
  static void Listen();

  using nsIWidget::Create;
  nsresult Create(nsIWidget* aParent, const LayoutDeviceIntRect& aRect,
                  const InitData&) override;
  void Destroy() override;
  void Show(bool aState) override;
  bool IsVisible() const override { return mVisible; }
  void Move(const DesktopPoint&) override;
  void Resize(const DesktopSize&, bool aRepaint) override;
  void Resize(const DesktopRect&, bool aRepaint) override;
  void SetSizeMode(nsSizeMode aMode) override;
  nsSizeMode SizeMode() override { return mSizeMode; }
  void Enable(bool aState) override { mEnabled = aState; }
  bool IsEnabled() const override { return mEnabled; }
  void SetFocus(Raise, mozilla::dom::CallerType) override;
  LayoutDeviceIntRect GetBounds() override { return mBounds; }
  LayoutDeviceIntPoint WidgetToScreenOffset() override {
    return mBounds.TopLeft();
  }
  void Invalidate(const LayoutDeviceIntRect&) override {}
  void* GetNativeData(uint32_t) override { return nullptr; }
  nsresult SetTitle(const nsAString& aTitle) override;
  void SetCursor(const Cursor&) override;
  void SetInputContext(const InputContext& aContext,
                       const InputContextAction&) override {
    mInputContext = aContext;
  }
  InputContext GetInputContext() override { return mInputContext; }
  mozilla::widget::TextEventDispatcherListener*
  GetNativeTextEventDispatcherListener() override;
  TransparencyMode GetTransparencyMode() override { return mTransparency; }
  void SetTransparencyMode(TransparencyMode aMode) override;

  already_AddRefed<mozilla::gfx::DrawTarget> StartRemoteDrawing() override;
  void EndRemoteDrawingInRegion(mozilla::gfx::DrawTarget*,
                                const LayoutDeviceIntRegion&) override;

 private:
  ~nsWindow();
  bool FillsDisplay() const { return mWindowType == WindowType::TopLevel; }
  void SetBounds(LayoutDeviceIntRect);
  void Place();
  void Activate();

  static void HandleEvent(const RioEvent&);
  static nsWindow* At(int32_t aX, int32_t aY);
  static bool Rollup(const RioEvent&);
  void HandleMouse(const RioEvent&);
  void HandleKey(const RioEvent&);
  void SendMouse(mozilla::EventMessage, const RioEvent&);

  const RioLayer* mLayer;
  LayoutDeviceIntRect mBounds;
  InputContext mInputContext;
  TransparencyMode mTransparency = TransparencyMode::Opaque;
  nsSizeMode mSizeMode = nsSizeMode_Normal;
  bool mVisible = false;
  bool mEnabled = true;
  bool mDestroyed = false;
};

#endif
