on run argv
    set launcherPath to item 1 of argv
    set literalScript to item 2 of argv
    set firstArgument to item 3 of argv
    return do shell script ((quoted form of launcherPath) & " -c " & (quoted form of literalScript) & " bashmac-automation " & (quoted form of firstArgument))
end run
