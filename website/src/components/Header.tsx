import { useState, useEffect } from "react";
import { Sun, Moon, Menu, ArrowDownToLine } from "lucide-react";
import { macInstaller, navigation } from "@/config/site";
import { Button } from "@/components/ui/button";
import {
  NavigationMenu,
  NavigationMenuList,
  NavigationMenuItem,
  NavigationMenuLink,
} from "@/components/ui/navigation-menu";
import {
  Sheet,
  SheetContent,
  SheetTrigger,
  SheetTitle,
  SheetDescription,
  SheetClose,
} from "@/components/ui/sheet";
import {
  Tooltip,
  TooltipTrigger,
  TooltipContent,
} from "@/components/ui/tooltip";
import {
  DropdownMenu,
  DropdownMenuTrigger,
  DropdownMenuContent,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
} from "@/components/ui/dropdown-menu";
export function Brand() {
  return (
    <a href="#home" className="brand flex items-center">
      <img src="/icon.png" width="42" height="42" alt="" />
      CraftPack
    </a>
  );
}
function Theme() {
  const [theme, setTheme] = useState(
    document.documentElement.dataset.theme || "dark",
  );
  function change(value: string) {
    document.documentElement.dataset.theme = value;
    setTheme(value);
    try {
      localStorage.theme = value;
    } catch {
      /* Storage disabled */
    }
  }
  return (
    <DropdownMenu>
      <Tooltip>
        <TooltipTrigger asChild>
          <DropdownMenuTrigger asChild>
            <Button
              variant="ghost"
              size="icon"
              className="icon"
              aria-label="Choose theme"
            >
              {theme === "dark" ? <Sun /> : <Moon />}
            </Button>
          </DropdownMenuTrigger>
        </TooltipTrigger>
        <TooltipContent>Choose theme</TooltipContent>
      </Tooltip>
      <DropdownMenuContent align="end">
        <DropdownMenuRadioGroup value={theme} onValueChange={change}>
          <DropdownMenuRadioItem value="dark">
            <Moon />
            Dark
          </DropdownMenuRadioItem>
          <DropdownMenuRadioItem value="light">
            <Sun />
            Light
          </DropdownMenuRadioItem>
        </DropdownMenuRadioGroup>
      </DropdownMenuContent>
    </DropdownMenu>
  );
}
export function Header() {
  const [active, setActive] = useState("");
  useEffect(() => {
    let observer: IntersectionObserver;
    function observe() {
      observer?.disconnect();
      observer = new IntersectionObserver(
        (entries) => {
          for (const entry of entries)
            if (entry.isIntersecting) setActive("#" + entry.target.id);
        },
        {
          rootMargin:
            "-" +
            Math.round(innerHeight * 0.24) +
            "px 0px -" +
            Math.round(innerHeight * 0.7) +
            "px 0px",
        },
      );
      document
        .querySelectorAll("main section")
        .forEach((s) => observer.observe(s));
    }
    const mounts = new MutationObserver(observe);
    mounts.observe(document.querySelector("main")!, { childList: true });
    observe();
    window.addEventListener("resize", observe);
    return () => {
      observer.disconnect();
      mounts.disconnect();
      window.removeEventListener("resize", observe);
    };
  }, []);
  return (
    <header className="bar glass flex items-center justify-between">
      <Brand />
      <NavigationMenu className="desktop" viewport={false} aria-label="Main">
        <NavigationMenuList>
          {navigation.map(([name, url]) => (
            <NavigationMenuItem key={url}>
              <NavigationMenuLink active={url === active} href={url}>
                {name}
              </NavigationMenuLink>
            </NavigationMenuItem>
          ))}
        </NavigationMenuList>
      </NavigationMenu>
      <div className="flex items-center gap-3">
        <Theme />
        <Button asChild className="smallButton">
          <a href={macInstaller?.url ?? "#install"}>
            <ArrowDownToLine />
            {macInstaller ? "Mac (M-series)" : "Get CraftPack"}
          </a>
        </Button>
        <Sheet>
          <SheetTrigger asChild>
            <Button variant="ghost" className="icon mobile" aria-label="Menu">
              <Menu />
            </Button>
          </SheetTrigger>
          <SheetContent className="p-6 gap-7">
            <SheetTitle>
              <Brand />
            </SheetTitle>
            <SheetDescription className="sr-only">
              Site navigation
            </SheetDescription>
            <nav className="sheetLinks flex flex-col">
              {navigation.map(([name, url]) => (
                <SheetClose key={name} asChild>
                  <a href={url}>{name}</a>
                </SheetClose>
              ))}
            </nav>
          </SheetContent>
        </Sheet>
      </div>
    </header>
  );
}
