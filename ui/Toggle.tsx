import * as Switch from "@radix-ui/react-switch";

export function Toggle({
  value,
  set,
  title,
  desc,
  disabled,
}: {
  value: boolean;
  set: (b: boolean) => void;
  title: string;
  desc?: string;
  disabled?: boolean;
}) {
  return (
    <div className="row">
      <div>
        <b>{title}</b>
        <p>{desc}</p>
      </div>
      <Switch.Root
        className="switch"
        disabled={disabled}
        checked={value}
        onCheckedChange={set}
        aria-label={title}
      >
        <Switch.Thumb />
      </Switch.Root>
    </div>
  );
}
