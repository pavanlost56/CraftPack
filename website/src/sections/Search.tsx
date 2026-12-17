import {
  Command,
  CommandInput,
  CommandList,
  CommandItem,
  CommandEmpty,
} from "@/components/ui/command";
import {
  Dialog,
  DialogContent,
  DialogTitle,
  DialogDescription,
} from "@/components/ui/dialog";
import { ScrollArea } from "@/components/ui/scroll-area";
import { BookOpen } from "lucide-react";
export default function Search({
  docs,
  onSelect,
  close,
}: {
  docs: string[][];
  onSelect: (id: string) => void;
  close: () => void;
}) {
  return (
    <Dialog
      open
      onOpenChange={(open) => {
        if (!open) close();
      }}
    >
      <DialogContent className="searchPanel p-0 overflow-hidden">
        <DialogTitle className="sr-only">Search documentation</DialogTitle>
        <DialogDescription className="sr-only">
          Use arrow keys and Enter to open a guide.
        </DialogDescription>
        <Command
          label="Guide search"
          filter={(title, query, keywords = []) => {
            const q = query.trim().toLowerCase();
            return title.toLowerCase().includes(q)
              ? 1
              : keywords.join(" ").toLowerCase().includes(q)
                ? 0.5
                : 0;
          }}
        >
          <CommandInput placeholder="Search the guide…" />
          <ScrollArea className="h-[min(45vh,300px)]">
            <CommandList className="max-h-none overflow-visible p-2">
              <CommandEmpty>No matching topics.</CommandEmpty>
              {docs.map(([title, body], i) => (
                <CommandItem
                  key={title}
                  value={title}
                  keywords={body.split(" ")}
                  onSelect={() => onSelect(String(i))}
                >
                  <BookOpen />
                  {title}
                </CommandItem>
              ))}
            </CommandList>
          </ScrollArea>
        </Command>
      </DialogContent>
    </Dialog>
  );
}
