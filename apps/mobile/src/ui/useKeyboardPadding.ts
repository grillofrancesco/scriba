import { useCallback, useEffect, useRef, useState } from "react";
import { Keyboard, type LayoutChangeEvent } from "react-native";

/**
 * Bottom padding that keeps content above the keyboard. Android resizes the
 * window for the keyboard (adjustResize) on some versions and not on others
 * (edge-to-edge): pad only by the part of the keyboard the resize didn't
 * already take away. Attach `onLayout` to the screen's root view.
 */
export function useKeyboardPadding() {
  const [keyboard, setKeyboard] = useState(0);
  const [height, setHeight] = useState(0);
  const baseHeight = useRef(0);

  useEffect(() => {
    const show = Keyboard.addListener("keyboardDidShow", (e) => setKeyboard(e.endCoordinates.height));
    const hide = Keyboard.addListener("keyboardDidHide", () => setKeyboard(0));
    return () => {
      show.remove();
      hide.remove();
    };
  }, []);

  // The app is portrait-only, so the height without keyboard is the largest
  // one seen (the resize can be reported before keyboardDidShow).
  const onLayout = useCallback((e: LayoutChangeEvent) => {
    const h = e.nativeEvent.layout.height;
    baseHeight.current = Math.max(baseHeight.current, h);
    setHeight(h);
  }, []);

  const shrunk = Math.max(0, baseHeight.current - height);
  const padding = keyboard > 0 ? Math.max(0, keyboard - shrunk) : 0;
  return { padding, onLayout };
}
