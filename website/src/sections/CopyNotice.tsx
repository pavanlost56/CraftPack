import { useEffect } from "react";
import { toast } from "sonner";
import { Toaster } from "@/components/ui/sonner";
export default function CopyNotice({
  count,
  message = "Commands copied",
}: {
  count: number;
  message?: string;
}) {
  useEffect(() => {
    toast.success(message, { id: "copied" });
  }, [count, message]);
  return <Toaster position="bottom-center" />;
}
