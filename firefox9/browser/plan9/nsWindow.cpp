/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

#include "nsWindow.h"

#include "mozilla/ClearOnShutdown.h"
#include "mozilla/MouseEvents.h"
#include "mozilla/StaticPtr.h"
#include "mozilla/TextEventDispatcher.h"
#include "mozilla/TextEventDispatcherListener.h"
#include "mozilla/TextEvents.h"
#include "mozilla/WidgetUtils.h"
#include "mozilla/dom/WheelEventBinding.h"
#include "mozilla/gfx/2D.h"
#include "mozilla/widget/ScreenManager.h"
#include "nsAppShell.h"
#include "nsIRollupListener.h"
#include "nsIWidgetListener.h"
#include "nsTArray.h"

using namespace mozilla;
using namespace mozilla::gfx;
using namespace mozilla::widget;

// All windows, and the shown ones without menus, of which the last is active.
static nsTArray<nsWindow*> sWindows;
static nsTArray<nsWindow*> sActive;
// The window that the mouse is in, and the one that a button was pressed in,
// which gets all mouse events until no button is down.
static nsWindow* sHover;
static nsWindow* sPressed;

static RioRect ToRio(const LayoutDeviceIntRect& aRect) {
  return {aRect.x, aRect.y, aRect.width, aRect.height};
}

static LayoutDeviceIntRect DisplayRect() {
  RioRect size = rio_size();
  return LayoutDeviceIntRect(0, 0, size.width, size.height);
}

static void UpdateScreen() {
  LayoutDeviceIntRect rect = DisplayRect();
  AutoTArray<RefPtr<Screen>, 1> screens;
  screens.AppendElement(MakeRefPtr<Screen>(
      rect, rect, 24, 24, 0, DesktopToLayoutDeviceScale(),
      CSSToLayoutDeviceScale(), 96.0f, Screen::IsPseudoDisplay::No,
      Screen::IsHDR::No, 80.0f, 1000.0f));
  ScreenManager::Refresh(std::move(screens));
}

nsWindow::nsWindow() : mLayer(rio_layer_new()) { sWindows.AppendElement(this); }

nsWindow::~nsWindow() {
  Destroy();
  rio_layer_free(mLayer);
}

void nsWindow::Listen() {
  UpdateScreen();
  rio_listen([](const RioEvent* aEvent) {
    nsAppShell::Post([event = *aEvent] { HandleEvent(event); });
  });
}

nsresult nsWindow::Create(nsIWidget* aParent, const LayoutDeviceIntRect& aRect,
                          const InitData& aInitData) {
  BaseCreate(aParent, aInitData);
  mTransparency = aInitData.mTransparencyMode;
  mBounds = FillsDisplay() ? DisplayRect() : aRect;
  Place();
  return NS_OK;
}

void nsWindow::Destroy() {
  if (mDestroyed) {
    return;
  }
  mDestroyed = true;
  RefPtr<nsWindow> kungFuDeathGrip(mRefCnt ? this : nullptr);
  Show(false);
  sWindows.RemoveElement(this);
  if (sHover == this) {
    sHover = nullptr;
  }
  if (sPressed == this) {
    sPressed = nullptr;
  }
  if (mRefCnt) {
    nsIWidget::OnDestroy();
    nsIWidget::Destroy();
  }
}

void nsWindow::Place() {
  rio_layer_place(mLayer, ToRio(mBounds), mVisible,
                  mTransparency == TransparencyMode::Opaque);
}

void nsWindow::Activate() {
  nsWindow* old = sActive.IsEmpty() ? nullptr : sActive.LastElement();
  if (old == this) {
    return;
  }
  sActive.RemoveElement(this);
  sActive.AppendElement(this);
  rio_layer_raise(mLayer);
  if (old && old->mWidgetListener) {
    old->mWidgetListener->WindowDeactivated();
  }
  if (mWidgetListener) {
    mWidgetListener->WindowActivated();
  }
}

void nsWindow::Show(bool aState) {
  if (aState == mVisible || (aState && mDestroyed)) {
    return;
  }
  mVisible = aState;
  Place();
  if (mWindowType == WindowType::Popup) {
    if (aState) {
      rio_layer_raise(mLayer);
    }
  } else if (aState) {
    Activate();
  } else {
    bool wasActive = !sActive.IsEmpty() && sActive.LastElement() == this;
    sActive.RemoveElement(this);
    if (wasActive && !sActive.IsEmpty() &&
        sActive.LastElement()->mWidgetListener) {
      sActive.LastElement()->mWidgetListener->WindowActivated();
    }
  }
}

void nsWindow::SetBounds(LayoutDeviceIntRect aRect) {
  if (FillsDisplay()) {
    aRect = DisplayRect();
  } else if (mWindowType != WindowType::Popup) {
    // Dialogs have no title bar to move them by, so all of it must be seen.
    aRect = aRect.MoveInsideAndClamp(DisplayRect());
  }
  LayoutDeviceIntRect old = mBounds;
  mBounds = aRect;
  Place();
  if (old.TopLeft() != mBounds.TopLeft()) {
    NotifyWindowMoved(mBounds.TopLeft());
  }
  if (old.Size() != mBounds.Size()) {
    for (nsIWidgetListener* listener :
         {mWidgetListener, mAttachedWidgetListener}) {
      if (listener) {
        listener->WindowResized(this, mBounds.Size());
      }
    }
  }
}

void nsWindow::Move(const DesktopPoint& aPoint) {
  auto point = LayoutDeviceIntPoint::Round(aPoint * GetDesktopToDeviceScale());
  SetBounds(LayoutDeviceIntRect(point, mBounds.Size()));
}

void nsWindow::Resize(const DesktopSize& aSize, bool) {
  auto size = LayoutDeviceIntSize::Round(aSize * GetDesktopToDeviceScale());
  ConstrainSize(&size.width, &size.height);
  SetBounds(LayoutDeviceIntRect(mBounds.TopLeft(), size));
}

void nsWindow::Resize(const DesktopRect& aRect, bool) {
  auto rect = LayoutDeviceIntRect::Round(aRect * GetDesktopToDeviceScale());
  ConstrainSize(&rect.width, &rect.height);
  SetBounds(rect);
}

void nsWindow::SetSizeMode(nsSizeMode aMode) {
  // The windows fill the display in every mode.
  if (mSizeMode != aMode) {
    mSizeMode = aMode;
    if (mWidgetListener) {
      mWidgetListener->SizeModeChanged(aMode);
    }
  }
}

void nsWindow::SetFocus(Raise aRaise, dom::CallerType) {
  auto* top = static_cast<nsWindow*>(GetTopLevelWidget());
  if (aRaise == Raise::Yes && top && top->mVisible &&
      top->mWindowType != WindowType::Popup) {
    top->Activate();
  }
}

nsresult nsWindow::SetTitle(const nsAString& aTitle) {
  NS_ConvertUTF16toUTF8 title(aTitle);
  rio_set_title(title.get(), title.Length());
  return NS_OK;
}

void nsWindow::SetTransparencyMode(TransparencyMode aMode) {
  if (mTransparency != aMode) {
    mTransparency = aMode;
    Place();
  }
}

void nsWindow::SetCursor(const Cursor& aCursor) {
  if (!mUpdateCursor && mCursor == aCursor) {
    return;
  }
  mUpdateCursor = false;
  mCursor = aCursor;
  // Offset, what to clear and what to set, as in cursor(6).
  static const uint8_t kHand[72] = {
      0xFF, 0xFF, 0xFF, 0xFA, 0xFF, 0xFF, 0xFF, 0xFF,  // -6, -1
      0x0E, 0x00, 0x1F, 0x00, 0x1F, 0x00, 0x1F, 0x00, 0x1F, 0xF0, 0x1F,
      0xFE, 0x7F, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x7F, 0xFF,
      0x3F, 0xFF, 0x3F, 0xFE, 0x1F, 0xFE, 0x0F, 0xFC, 0x0F, 0xFC,  //
      0x00, 0x00, 0x0E, 0x00, 0x0A, 0x00, 0x0A, 0x00, 0x0A, 0x00, 0x0B,
      0xB0, 0x0A, 0xAE, 0x6A, 0xAA, 0x58, 0x02, 0x48, 0x02, 0x20, 0x02,
      0x10, 0x02, 0x10, 0x04, 0x08, 0x04, 0x07, 0xF8, 0x00, 0x00};
  static const uint8_t kText[72] = {
      0xFF, 0xFF, 0xFF, 0xF9, 0xFF, 0xFF, 0xFF, 0xF8,  // -7, -8
      0x3E, 0xF8, 0x3F, 0xF8, 0x3F, 0xF8, 0x07, 0xC0, 0x03, 0x80, 0x03,
      0x80, 0x03, 0x80, 0x03, 0x80, 0x03, 0x80, 0x03, 0x80, 0x03, 0x80,
      0x03, 0x80, 0x07, 0xC0, 0x3F, 0xF8, 0x3F, 0xF8, 0x3E, 0xF8,  //
      0x00, 0x00, 0x1C, 0x70, 0x02, 0x80, 0x01, 0x00, 0x01, 0x00, 0x01,
      0x00, 0x01, 0x00, 0x01, 0x00, 0x01, 0x00, 0x01, 0x00, 0x01, 0x00,
      0x01, 0x00, 0x01, 0x00, 0x02, 0x80, 0x1C, 0x70, 0x00, 0x00};
  switch (aCursor.mDefaultCursor) {
    case eCursor_hyperlink:
      return rio_set_cursor(&kHand);
    case eCursor_select:
      return rio_set_cursor(&kText);
    default:
      return rio_set_cursor(nullptr);
  }
}

// On the compositor's thread, like the next one.
already_AddRefed<DrawTarget> nsWindow::StartRemoteDrawing() {
  LayoutDeviceIntSize size = mBounds.Size();
  if (size.IsEmpty()) {
    return nullptr;
  }
  uint32_t* pixels = rio_layer_begin(mLayer, size.width, size.height);
  return Factory::CreateDrawTargetForData(
      BackendType::SKIA, reinterpret_cast<uint8_t*>(pixels),
      size.ToUnknownSize(), size.width * 4, SurfaceFormat::B8G8R8A8);
}

void nsWindow::EndRemoteDrawingInRegion(DrawTarget*,
                                        const LayoutDeviceIntRegion& aRegion) {
  AutoTArray<RioRect, 16> parts;
  for (auto iter = aRegion.RectIter(); !iter.Done(); iter.Next()) {
    parts.AppendElement(ToRio(iter.Get()));
  }
  rio_layer_end(mLayer, parts.Elements(), parts.Length());
}

nsWindow* nsWindow::At(int32_t aX, int32_t aY) {
  const RioLayer* layer = rio_layer_at(aX, aY);
  for (nsWindow* window : sWindows) {
    if (window->mLayer == layer) {
      return window;
    }
  }
  return nullptr;
}

static Modifiers ToModifiers(const RioEvent& aEvent) {
  return ((aEvent.modifiers & 1) ? MODIFIER_SHIFT : 0) |
         ((aEvent.modifiers & 2) ? MODIFIER_CONTROL : 0) |
         ((aEvent.modifiers & 4) ? MODIFIER_ALT : 0);
}

void nsWindow::HandleEvent(const RioEvent& aEvent) {
  switch (aEvent.kind) {
    case RioKind::Resize: {
      UpdateScreen();
      nsTArray<RefPtr<nsWindow>> windows;
      for (nsWindow* window : sWindows) {
        windows.AppendElement(window);
      }
      for (nsWindow* window : windows) {
        if (!window->mDestroyed && window->mWindowType != WindowType::Popup) {
          window->SetBounds(window->mBounds);
        }
      }
      return;
    }
    case RioKind::Close: {
      nsTArray<RefPtr<nsWindow>> windows;
      for (nsWindow* window : sActive) {
        windows.AppendElement(window);
      }
      for (nsWindow* window : windows) {
        if (!window->mDestroyed && window->mWidgetListener) {
          window->mWidgetListener->RequestWindowClose(window);
        }
      }
      return;
    }
    case RioKind::KeyDown:
    case RioKind::KeyUp:
      if (!sActive.IsEmpty()) {
        RefPtr<nsWindow> window = sActive.LastElement();
        window->HandleKey(aEvent);
      }
      return;
    default:
      break;
  }

  if ((aEvent.kind == RioKind::Press || aEvent.kind == RioKind::Wheel) &&
      Rollup(aEvent)) {
    return;
  }
  RefPtr<nsWindow> window = sPressed ? sPressed : At(aEvent.x, aEvent.y);
  if (window != sHover) {
    if (RefPtr<nsWindow> old = sHover) {
      WidgetMouseEvent event(true, eMouseExitFromWidget, old);
      event.mExitFrom = Some(window ? WidgetMouseEvent::ePlatformChild
                                    : WidgetMouseEvent::ePlatformTopLevel);
      event.mRefPoint = LayoutDeviceIntPoint(aEvent.x, aEvent.y) -
                        old->mBounds.TopLeft();
      old->DispatchInputEvent(&event);
    }
    sHover = window;
    if (window) {
      window->mUpdateCursor = true;
      window->SendMouse(eMouseEnterIntoWidget, aEvent);
    }
  }
  if (aEvent.kind == RioKind::Press && !sPressed) {
    sPressed = window;
  } else if (aEvent.kind == RioKind::Release && !aEvent.buttons) {
    sPressed = nullptr;
  }
  if (window && window->mEnabled && !window->mDestroyed) {
    window->HandleMouse(aEvent);
  }
}

// Closes the open menus if the event is outside of them. Returns whether that
// was all that it is for.
bool nsWindow::Rollup(const RioEvent& aEvent) {
  nsIRollupListener* listener = GetActiveRollupListener();
  if (!listener || !listener->GetRollupWidget()) {
    return false;
  }
  bool wheel = aEvent.kind == RioKind::Wheel;
  AutoTArray<nsIWidget*, 5> chain;
  uint32_t sameType = listener->GetSubmenuWidgetChain(&chain);
  nsIWidget* at = At(aEvent.x, aEvent.y);
  nsIRollupListener::RollupOptions options;
  auto index = chain.IndexOf(at);
  if (index != chain.NoIndex) {
    if (index < sameType) {
      return false;
    }
    options.mCount = sameType;
  }
  bool consume = wheel && listener->ShouldConsumeOnMouseWheelEvent();
  if (wheel && !listener->ShouldRollupOnMouseWheelEvent()) {
    return consume;
  }
  LayoutDeviceIntPoint point(aEvent.x, aEvent.y);
  if (!wheel) {
    options.mPoint = &point;
  }
  return listener->Rollup(options) || consume;
}

void nsWindow::SendMouse(EventMessage aMessage, const RioEvent& aEvent) {
  auto fill = [&](WidgetMouseEventBase& aTo) {
    aTo.mRefPoint =
        LayoutDeviceIntPoint(aEvent.x, aEvent.y) - mBounds.TopLeft();
    aTo.mModifiers = ToModifiers(aEvent);
    aTo.mButton = aEvent.button == 2   ? MouseButton::eMiddle
                  : aEvent.button == 4 ? MouseButton::eSecondary
                                       : MouseButton::ePrimary;
    aTo.mButtons = (aEvent.buttons & 1 ? MouseButtonsFlag::ePrimaryFlag : 0) |
                   (aEvent.buttons & 2 ? MouseButtonsFlag::eMiddleFlag : 0) |
                   (aEvent.buttons & 4 ? MouseButtonsFlag::eSecondaryFlag : 0);
  };
  if (aMessage == eWheel) {
    WidgetWheelEvent event(true, eWheel, this);
    fill(event);
    event.mDeltaMode = dom::WheelEvent_Binding::DOM_DELTA_LINE;
    event.mDeltaY = 3 * aEvent.wheel;
    event.mWheelTicksY = aEvent.wheel;
    DispatchInputEvent(&event);
  } else if (aMessage == eContextMenu) {
    WidgetPointerEvent event(true, eContextMenu, this);
    fill(event);
    event.mClickCount = aEvent.clicks;
    DispatchInputEvent(&event);
  } else {
    WidgetMouseEvent event(true, aMessage, this);
    fill(event);
    event.mClickCount = aEvent.clicks;
    DispatchInputEvent(&event);
  }
}

void nsWindow::HandleMouse(const RioEvent& aEvent) {
  switch (aEvent.kind) {
    case RioKind::Move:
      return SendMouse(eMouseMove, aEvent);
    case RioKind::Release:
      return SendMouse(eMouseUp, aEvent);
    case RioKind::Wheel:
      return SendMouse(eWheel, aEvent);
    case RioKind::Press:
      SendMouse(eMouseDown, aEvent);
      if (aEvent.button == 4 && !mDestroyed) {
        SendMouse(eContextMenu, aEvent);
      }
      return;
    default:
      return;
  }
}

namespace {
struct Key {
  uint32_t mRune;
  KeyNameIndex mName;
  CodeNameIndex mCode;
  uint32_t mKeyCode;
};
}  // namespace

// The keys that give no text, by keyboard.h.
static constexpr Key kKeys[] = {
    {0x08, KEY_NAME_INDEX_Backspace, CODE_NAME_INDEX_Backspace, NS_VK_BACK},
    {0x09, KEY_NAME_INDEX_Tab, CODE_NAME_INDEX_Tab, NS_VK_TAB},
    {0x0A, KEY_NAME_INDEX_Enter, CODE_NAME_INDEX_Enter, NS_VK_RETURN},
    {0x0D, KEY_NAME_INDEX_Enter, CODE_NAME_INDEX_Enter, NS_VK_RETURN},
    {0x1B, KEY_NAME_INDEX_Escape, CODE_NAME_INDEX_Escape, NS_VK_ESCAPE},
    {0x7F, KEY_NAME_INDEX_Delete, CODE_NAME_INDEX_Delete, NS_VK_DELETE},
    {0xF001, KEY_NAME_INDEX_F1, CODE_NAME_INDEX_F1, NS_VK_F1},
    {0xF002, KEY_NAME_INDEX_F2, CODE_NAME_INDEX_F2, NS_VK_F2},
    {0xF003, KEY_NAME_INDEX_F3, CODE_NAME_INDEX_F3, NS_VK_F3},
    {0xF004, KEY_NAME_INDEX_F4, CODE_NAME_INDEX_F4, NS_VK_F4},
    {0xF005, KEY_NAME_INDEX_F5, CODE_NAME_INDEX_F5, NS_VK_F5},
    {0xF006, KEY_NAME_INDEX_F6, CODE_NAME_INDEX_F6, NS_VK_F6},
    {0xF007, KEY_NAME_INDEX_F7, CODE_NAME_INDEX_F7, NS_VK_F7},
    {0xF008, KEY_NAME_INDEX_F8, CODE_NAME_INDEX_F8, NS_VK_F8},
    {0xF009, KEY_NAME_INDEX_F9, CODE_NAME_INDEX_F9, NS_VK_F9},
    {0xF00A, KEY_NAME_INDEX_F10, CODE_NAME_INDEX_F10, NS_VK_F10},
    {0xF00B, KEY_NAME_INDEX_F11, CODE_NAME_INDEX_F11, NS_VK_F11},
    {0xF00C, KEY_NAME_INDEX_F12, CODE_NAME_INDEX_F12, NS_VK_F12},
    {0xF00D, KEY_NAME_INDEX_Home, CODE_NAME_INDEX_Home, NS_VK_HOME},
    {0xF00E, KEY_NAME_INDEX_ArrowUp, CODE_NAME_INDEX_ArrowUp, NS_VK_UP},
    {0xF00F, KEY_NAME_INDEX_PageUp, CODE_NAME_INDEX_PageUp, NS_VK_PAGE_UP},
    {0xF011, KEY_NAME_INDEX_ArrowLeft, CODE_NAME_INDEX_ArrowLeft, NS_VK_LEFT},
    {0xF012, KEY_NAME_INDEX_ArrowRight, CODE_NAME_INDEX_ArrowRight,
     NS_VK_RIGHT},
    {0xF013, KEY_NAME_INDEX_PageDown, CODE_NAME_INDEX_PageDown,
     NS_VK_PAGE_DOWN},
    {0xF014, KEY_NAME_INDEX_Insert, CODE_NAME_INDEX_Insert, NS_VK_INSERT},
    {0xF015, KEY_NAME_INDEX_Alt, CODE_NAME_INDEX_AltLeft, NS_VK_ALT},
    {0xF016, KEY_NAME_INDEX_Shift, CODE_NAME_INDEX_ShiftLeft, NS_VK_SHIFT},
    {0xF017, KEY_NAME_INDEX_Control, CODE_NAME_INDEX_ControlLeft,
     NS_VK_CONTROL},
    {0xF018, KEY_NAME_INDEX_End, CODE_NAME_INDEX_End, NS_VK_END},
    {0xF800, KEY_NAME_INDEX_ArrowDown, CODE_NAME_INDEX_ArrowDown, NS_VK_DOWN},
};

// Keys are not sent without one. There is no input method that would want to
// know anything.
class KeyListener final : public TextEventDispatcherListener {
 public:
  NS_DECL_ISUPPORTS
  NS_IMETHOD NotifyIME(TextEventDispatcher* aDispatcher,
                       const IMENotification& aNotification) override {
    switch (aNotification.mMessage) {
      case REQUEST_TO_COMMIT_COMPOSITION:
      case REQUEST_TO_CANCEL_COMPOSITION:
        return NS_OK;
      default:
        return NS_ERROR_NOT_IMPLEMENTED;
    }
  }
  NS_IMETHOD_(IMENotificationRequests) GetIMENotificationRequests() override {
    return IMENotificationRequests();
  }
  NS_IMETHOD_(void) OnRemovedFrom(TextEventDispatcher*) override {}
  NS_IMETHOD_(void)
  WillDispatchKeyboardEvent(TextEventDispatcher*, WidgetKeyboardEvent&,
                            uint32_t, void*) override {}

 private:
  ~KeyListener() = default;
};

NS_IMPL_ISUPPORTS(KeyListener, TextEventDispatcherListener,
                  nsISupportsWeakReference)

TextEventDispatcherListener* nsWindow::GetNativeTextEventDispatcherListener() {
  static StaticRefPtr<KeyListener> sListener;
  if (!sListener) {
    sListener = new KeyListener();
    ClearOnShutdown(&sListener);
  }
  return sListener;
}

void nsWindow::HandleKey(const RioEvent& aEvent) {
  bool down = aEvent.kind == RioKind::KeyDown;
  WidgetKeyboardEvent event(true, down ? eKeyDown : eKeyUp, this);
  event.mModifiers = ToModifiers(aEvent);
  event.mIsRepeat = aEvent.repeat;
  bool found = false;
  for (const Key& key : kKeys) {
    if (key.mRune == aEvent.key) {
      event.mKeyNameIndex = key.mName;
      event.mCodeNameIndex = key.mCode;
      event.mKeyCode = key.mKeyCode;
      found = true;
      break;
    }
  }
  if (!found) {
    // With control the text is a control character, so the key has to do.
    uint32_t text = aEvent.text < 0x20 ? aEvent.key : aEvent.text;
    if (text >= 0xE000 && text < 0xF900) {
      return;
    }
    size_t length;
    const char* code = rio_key_code(aEvent.key, &length);
    event.mCodeNameIndex = WidgetKeyboardEvent::GetCodeNameIndex(
        NS_ConvertASCIItoUTF16(code, length));
    event.mKeyNameIndex = KEY_NAME_INDEX_USE_STRING;
    AppendUCS4ToUTF16(text, event.mKeyValue);
    event.mKeyCode = WidgetUtils::ComputeKeyCodeFromChar(aEvent.key);
  }
  RefPtr<TextEventDispatcher> dispatcher = GetTextEventDispatcher();
  if (NS_FAILED(dispatcher->BeginNativeInputTransaction())) {
    return;
  }
  nsEventStatus status = nsEventStatus_eIgnore;
  bool sent = dispatcher->DispatchKeyboardEvent(event.mMessage, event, status);
  if (down && sent && !mDestroyed && status != nsEventStatus_eConsumeNoDefault) {
    dispatcher->MaybeDispatchKeypressEvents(event, status);
  }
}
