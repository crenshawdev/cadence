# How to write the code

Work out what the things in the job are before you write any code: what each one knows, what it does itself, and how it can go wrong. The code follows from that.

Before you design the types, work out every way each operation can end. What comes back has to say which one it was.

The project's own way of doing things comes first. When it already has a way to save, to handle errors or to test, use that and don't write a second one. When an approved design replaces an existing convention, follow the new design within the scope of that change.

Old code tells you what has to happen, not how to write it. Don't keep its functions and just put new types in them.

When you fix a bug, ask which of these rules would have prevented it. If one would have, fix the cause everywhere, not just in that one spot.

## Objects

- An object holds everything it needs to be that thing: its fields, its checks, how it's found and how it's saved.
- Objects hold other objects. A building has rooms, and a room has bookings.
- An object only loads what it needs to do the job it's been asked to do. Owning something doesn't mean it has to be loaded.
- A rule belongs to the object that can check it by itself. A booking has to end after it starts, so that's on the booking. Two bookings in one room can't overlap, so that's on the room.
- Something that spans everything belongs to the object that has everything. One person can't be in two rooms at the same time, and only the building has all the rooms, so that's on the building.
- When an object has to be handed something its parent holds, that work belongs to the parent.
- Every object saves itself, and a parent saves what's inside it. So you can save the whole building, or go down to one booking and save only that.
- A list has a save too, which saves each one in it. Write that once, for every list.
- What's the same for every object is written once, in a base class or whatever the language has for it. Each object only fills in what's its own.
- The parent saves first and gives its number to what's inside it.
- Something without a number gets added, and something with one gets updated. What didn't change isn't written. When somebody else changed the same row first, the save is refused.

```
building.book(room, booking)
building.save(transaction)
```

## Functions

- A function does one job.
- What belongs together happens in one function, so no caller can do half of it. If it takes a transaction, that's a parameter, and it can't be called without one.
- The object that goes in is the one that comes back, filled in with what was saved.
- Make it a function when you keep needing the same check.
- When a second place needs part of what a function does, move that part to the object that owns it and have both call it.
- Share code when both places would have to change for the same reason. Looking alike isn't enough.
- Leave it out when nothing needs it today.
- Comment only what the code can't say itself, usually in one line.

## Types

- Make it a type when several parts of the code have to know the same things about it.
- Values that belong together are one object, going in and coming out.
- When a new type needs what an existing one holds, use that one. When it needs only part of it, make that part a type both use.
- The number of a row has a type of its own for each table, so a room's number can't be passed where a booking's belongs.
- Check a value once, where it comes in from outside. After that its type guarantees it, and nothing checks it again.
- Anything that tells you something has a type, going in and coming out. No loose JSON, and no comparing text with "cancelled".

## When a second requirement comes along

`book` looks the room up, refuses one that doesn't exist and adds the booking. Nothing else needs that, so it's all in `book`. Then `move` has to look a room up too. A copy of those lines passes every test, until a closed room has to be refused as well and only one of the two gets changed. So the lookup goes to the building, which has the rooms, and both call it:

```
building.find(room)            looks it up, refuses one that doesn't exist
building.book(room, booking)   find(room), adds the booking
building.move(booking, room)   find(room), takes the booking out of its old room, adds it
```

`book` changes along with it, or its old lines are still a copy. What only one of them does stays there.

It's the same with a type. When a visit has a start and an end like a booking, both hold a `Period`. An invoice for a whole booking holds the booking, and doesn't list its fields again.

## Errors

- Handle an error where the code knows enough to decide what happens next. Anywhere else it goes up the chain, with its own type and what it's about, such as the room that doesn't exist.
- Catch the specific errors you can do something about, and never everything at once. The one place for that is the top of something that has to keep running, such as the loop of a service. There it's reported with its own words, and never answered as if it went well.
- Give a failure its own type when what you do next depends on which one it was, and handle every one of them.
- Keep the original error and its words, so the reason isn't lost on the way up.
- An error never turns into an empty answer. Empty means there isn't one. It never means the code couldn't look.
- When something fails halfway, nothing is saved, and whoever asked is told why.

## Tests

This part only counts when the job asks for tests.

- A rule is tested on the object that has it, without the command, page or request around it.
- What the objects share is tested once.
- What a type makes impossible needs no test.
- The tests of a command, page or request cover what it does itself: what it takes in and what it gives back.
