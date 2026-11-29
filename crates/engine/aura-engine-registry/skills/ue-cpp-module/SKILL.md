---
name: ue-cpp-module
description: "Load when writing C++ in an Unreal project: modules and .Build.cs, UCLASS/UPROPERTY/UFUNCTION, actors and components, Blueprint exposure, building from the command line, and Live Coding. UE 5.4+. Untested here: written against the UE 5.4 docs."
---
# Unreal C++ modules (UE 5.4+)

Untested here: Unreal isn't available on the machine these skills were written on. Macros, paths and commands follow the UE 5.4 docs; check them against the project's version and say if something differs.

## Layout
```
Source/MyGame/MyGame.Build.cs              # module rules: dependencies
Source/MyGame/Public/Actors/MyDoor.h
Source/MyGame/Private/Actors/MyDoor.cpp
Source/MyGame.Target.cs, MyGameEditor.Target.cs
```
Add a dependency in `.Build.cs`: `PublicDependencyModuleNames.AddRange(new string[] { "Core", "CoreUObject", "Engine", "InputCore", "EnhancedInput" });`. A new module also goes in the `.uproject`'s `Modules` list.

## Reflection
```cpp
#pragma once
#include "CoreMinimal.h"
#include "GameFramework/Actor.h"
#include "MyDoor.generated.h"          // last include

UCLASS()
class MYGAME_API AMyDoor : public AActor
{
    GENERATED_BODY()
public:
    AMyDoor();
    UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "Door")
    float OpenAngle = 90.f;
    UFUNCTION(BlueprintCallable, Category = "Door")
    void Open();
protected:
    UPROPERTY(VisibleAnywhere)
    TObjectPtr<UStaticMeshComponent> Mesh;   // TObjectPtr for member UObject pointers
};
```
- Create components in the constructor: `Mesh = CreateDefaultSubobject<UStaticMeshComponent>(TEXT("Mesh")); SetRootComponent(Mesh);`.
- `UPROPERTY` every UObject pointer you keep, so the garbage collector sees it.
- `BlueprintImplementableEvent` / `BlueprintNativeEvent` (with `_Implementation`) let Blueprint add behaviour.
- Use the engine's types: `FString`, `FName`, `TArray`, `TMap`, `FVector`; `UE_LOG(LogTemp, Warning, TEXT("%s"), *Name)` for logging (define your own category for real code).

## Build
- Windows: `Engine\Build\BatchFiles\Build.bat MyGameEditor Win64 Development -Project="C:\Proj\MyGame.uproject" -WaitMutex`.
- Linux / Mac: `Engine/Build/BatchFiles/Linux/Build.sh` / `Mac/Build.sh` with the same arguments.
- Regenerate project files after adding files: `GenerateProjectFiles` (or right-click the `.uproject`).
- Live Coding (Ctrl+Alt+F11) is fine for function bodies; restart the editor after changing headers, reflection macros or constructors.

`references/MyActor.h` and `MyActor.cpp` are a minimal actor with a mesh, a property and a Blueprint-callable function, to copy from.
