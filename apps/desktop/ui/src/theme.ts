import { useEffect, useState } from "react";
import type { Theme } from "./pill/view";

const query = "(prefers-color-scheme: dark)";

/** 시스템의 밝은·어두운 모양. 바뀌면 다시 그린다(색은 styles.css 가 맡고, 이 값은 대비 계산에만 쓴다). */
export function useTheme(): Theme {
  const read = (): Theme => (window.matchMedia(query).matches ? "dark" : "light");
  const [theme, setTheme] = useState<Theme>(read);
  useEffect(() => {
    const media = window.matchMedia(query);
    const onChange = () => setTheme(read());
    media.addEventListener("change", onChange);
    return () => media.removeEventListener("change", onChange);
  }, []);
  return theme;
}
