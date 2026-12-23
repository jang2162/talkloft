import { TextInput, type TextInputProps } from "@develma/ui";
import type { ReactNode, Ref } from "react";

type Props = Omit<TextInputProps, "type" | "value" | "autoComplete" | "spellCheck"> & { ref?: Ref<HTMLInputElement> };

// @develma/ui 0.7.0 의 `TextInput` 은 `ref` 를 `<input>` 에 넘기지만 타입에는 없다.
const Input = TextInput as (props: TextInputProps & Pick<Props, "ref">) => ReactNode;

/** 비밀값의 칸. 브라우저가 저장을 권하지 않게 하고, 값을 묶지 않는다(묶으면 DOM 의 `value` 속성에 남는다). */
export function KeyInput(props: Props) {
  return <Input type="password" autoComplete="new-password" spellCheck={false} {...props} />;
}
