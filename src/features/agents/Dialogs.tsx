import { useRef, useEffect } from "react";
import { useStoreHandle, useStoreValue } from "@usespice/react";
import { X } from "lucide-react";
import { agentStore } from "@/features/agents/store";
import { Search, type SearchProps } from "@/features/agents/Search";
import { type Panel } from "@/features/agents/Sidebar";
import { Settings, type SettingsProps } from "@/features/agents/Settings";
import { GatewayForm } from "@/features/agents/GatewayForm";
import type { Gateway, Task } from "@/edges/agents";
interface Props extends SettingsProps {
  panel: Panel;
  editing: Gateway | null;
  task?: Task;
  search: Omit<SearchProps, "close" | "tasks">;
  deleted: (id: string) => void;
  attachSkill: () => void;
}

export function Dialogs({
  panel,
  editing,
  task,
  defaults,
  setDefault,
  openGateway,
  close,
  search,
  deleted,
  attachSkill,
}: Props) {
  const actions = useStoreHandle(agentStore);
  const { tasks } = useStoreValue(actions.value);
  const failure = useStoreValue(actions.failure);
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    dialog.current?.showModal();
  }, []);
  const initial =
    panel === "Settings"
      ? "General"
      : panel === "Connect CLI"
        ? "Agents"
        : panel === "Models" || panel === "Keyboard shortcuts"
          ? panel
          : null;
  if (initial)
    return (
      <dialog ref={dialog} className="settings-screen" onCancel={close} aria-label="Settings">
        <Settings
          initial={initial}
          defaults={defaults}
          setDefault={setDefault}
          openGateway={openGateway}
          close={close}
        />
      </dialog>
    );
  return (
    <dialog
      ref={dialog}
      className={panel === "Search" ? "palette" : undefined}
      onCancel={close}
      aria-label={panel}
      onClick={(e) => {
        if (e.target === dialog.current) close();
      }}
    >
      <div className="modal-body">
        {panel !== "Search" && (
          <div className="msg-header">
            <strong>{panel}</strong>
            <button className="icon-btn" aria-label="Close" onClick={close}>
              <X size={16} />
            </button>
          </div>
        )}
        {panel === "Gateway" && <GatewayForm gateway={editing} close={close} />}
        {panel === "Search" && <Search tasks={tasks} close={close} {...search} />}
        {panel === "Skills" && (
          <>
            <p>
              Choose a SKILL.md file inside this project. Tex adds its relative path and asks the
              agent to follow the skill for this prompt.
            </p>
            <button className="btn-approve" onClick={attachSkill}>
              Attach project skill
            </button>
          </>
        )}
        {panel === "Delete task" && task && (
          <>
            <p>
              Delete this chat, transcript and pending reviews from Tex? Files on disk and records
              held by the agent or provider are unchanged.
            </p>
            <button
              className="btn-approve"
              onClick={async () => {
                if ((await actions.delete(task.id)) !== undefined) deleted(task.id);
              }}
            >
              Delete from Tex
            </button>
          </>
        )}
        {panel === "Rename task" && task && (
          <form
            className="rename"
            onSubmit={async (e) => {
              e.preventDefault();
              const title = new FormData(e.currentTarget).get("title");
              if (
                typeof title === "string" &&
                (await actions.update(task.id, title, task.archived)) !== undefined
              )
                close();
            }}
          >
            <input
              name="title"
              autoFocus
              aria-label="Task title"
              defaultValue={task.title}
              required
              maxLength={120}
            />
            <button className="btn-approve">Save</button>
          </form>
        )}
        {failure && panel !== "Gateway" && <p role="alert">{failure}</p>}
      </div>
    </dialog>
  );
}
