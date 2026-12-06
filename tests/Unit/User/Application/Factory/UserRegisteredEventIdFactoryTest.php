<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Application\Factory;

use App\Tests\Unit\UnitTestCase;
use App\User\Application\Factory\UserRegisteredEventIdFactory;
use App\User\Application\Message\UserRegisteredMessage;
use App\User\Domain\Entity\UserInterface;
use Symfony\Component\Uid\Factory\UuidFactory;

final class UserRegisteredEventIdFactoryTest extends UnitTestCase
{
    public function testTheSameMessageAlwaysGetsTheSameEventId(): void
    {
        $factory = new UserRegisteredEventIdFactory(new UuidFactory());
        $message = $this->message('0194a3b2-7c4d-7e5f-8a6b-1c2d3e4f5a6b');

        self::assertSame('9e46e739-e156-5452-a99f-96b1d0b80c15', $factory->create($message));
        self::assertSame($factory->create($message), $factory->create($message));
    }

    public function testDifferentMessagesGetDifferentEventIds(): void
    {
        $factory = new UserRegisteredEventIdFactory(new UuidFactory());

        self::assertNotSame(
            $factory->create($this->message($this->faker->uuid())),
            $factory->create($this->message($this->faker->uuid()))
        );
    }

    private function message(string $userId): UserRegisteredMessage
    {
        $user = $this->createMock(UserInterface::class);
        $user->method('getId')->willReturn($userId);

        return new UserRegisteredMessage($user);
    }
}
