import { useEffect, useRef, useState, type ReactNode } from "react";
import * as Select from "@radix-ui/react-select";
import { Check, ChevronDown } from "lucide-react";

type Choice = {
  id: string;
  label: string;
  detail?: string;
  icon?: ReactNode;
};
type Group = { title: string; choices: Choice[] };

type Props = {
  title: string;
  value: string;
  disabled?: boolean;
  onChange: (id: string) => void;
  className?: string;
  children?: ReactNode;
  wide?: boolean;
} & (
  { options: Choice[]; groups?: never } | { groups: Group[]; options?: never }
);

export function ChoiceMenu({
  title,
  value,
  disabled,
  onChange,
  groups,
  options,
  children,
  className = "choiceTrigger",
  wide = false,
}: Props) {
  const trigger = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(false);
  const sections = groups ?? [{ title: "", choices: options }];
  const choices = sections.flatMap((section) => section.choices);
  const selected = choices.find((choice) => choice.id === value);
  const locked = disabled || !choices.length;
  useEffect(() => {
    if (locked) setOpen(false);
  }, [locked]);
  return (
    <Select.Root
      open={open && !locked}
      onOpenChange={setOpen}
      disabled={locked}
      value={selected?.id ?? ""}
      onValueChange={(id) => {
        if (!locked && id !== value) onChange(id);
      }}
    >
      <Select.Trigger
        ref={trigger}
        className={className}
        aria-label={selected ? title + " · " + selected.label : title}
        title={selected?.label ?? title}
      >
        {children ?? <span>{selected?.label ?? title}</span>}
        <ChevronDown aria-hidden size={15} />
      </Select.Trigger>
      {/* A modal dialog makes anything portalled outside it inert. */}
      <Select.Portal
        container={open ? trigger.current?.closest("dialog") : undefined}
      >
        <Select.Content
          className={"modelMenu" + (wide ? " wideMenu" : "")}
          position="popper"
          align="start"
          sideOffset={6}
          collisionPadding={12}
          aria-label={title}
        >
          <Select.Viewport>
            {sections.map(
              ({ title, choices }) =>
                choices.length > 0 && (
                  <Select.Group className="modelGroup" key={title}>
                    {title && (
                      <Select.Label className="modelGroupTitle">
                        {title}
                      </Select.Label>
                    )}
                    {choices.map((choice) => (
                      <Select.Item
                        className="modelOption"
                        key={choice.id}
                        value={choice.id}
                        data-choice={choice.id}
                        textValue={choice.label}
                      >
                        {choice.icon}
                        <div className="choiceText">
                          <Select.ItemText>{choice.label}</Select.ItemText>
                          {choice.detail && <small>{choice.detail}</small>}
                        </div>
                        <Select.ItemIndicator className="choiceMark">
                          <Check size={16} strokeWidth={2.3} />
                        </Select.ItemIndicator>
                      </Select.Item>
                    ))}
                  </Select.Group>
                ),
            )}
          </Select.Viewport>
        </Select.Content>
      </Select.Portal>
    </Select.Root>
  );
}
