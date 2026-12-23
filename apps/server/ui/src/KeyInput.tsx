import { TextInput, type TextInputProps } from "@develma/ui";

type Props = Omit<TextInputProps, "type" | "value" | "autoComplete" | "spellCheck">;

/** 비밀값의 칸. 브라우저가 저장을 권하지 않게 하고, 값을 묶지 않는다(묶으면 DOM 의 `value` 속성에 남는다). */
export function KeyInput(props: Props) {
  return <TextInput type="password" autoComplete="new-password" spellCheck={false} {...props} />;
}
