<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Domain\Entity;

use App\Shared\Domain\Collection\DomainEventCollection;
use App\User\Domain\Entity\User;
use App\User\Domain\Event\EmailChangedEvent;
use App\User\Domain\ValueObject\UserUpdate;

final class UserEmailUpdateTest extends UserTestCase
{
    public function testCaseOnlyEmailResubmissionIsTreatedAsUnchanged(): void
    {
        $user = $this->createConfirmedUser('Own.User@Example.com');
        $this->userUpdateEventFactory->expects($this->never())
            ->method('createEmailChanged');

        $events = $this->updateEmail($user, '  own.user@EXAMPLE.com ');

        $this->assertCount(0, $events);
        $this->assertSame('Own.User@Example.com', $user->getEmail());
        $this->assertSame('own.user@example.com', $user->getNormalizedEmail());
        $this->assertTrue($user->isConfirmed());
    }

    public function testRealEmailChangeUnconfirmsTheUser(): void
    {
        $user = $this->createConfirmedUser($this->faker->unique()->safeEmail());
        $newEmail = 'completely.different@example.org';
        $this->userUpdateEventFactory->method('createEmailChanged')
            ->willReturn(new EmailChangedEvent(
                (string) $user->getId(),
                $newEmail,
                $user->getEmail(),
                $this->faker->uuid()
            ));

        $events = $this->updateEmail($user, $newEmail);

        $this->assertCount(1, $events);
        $this->assertSame($newEmail, $user->getEmail());
        $this->assertFalse($user->isConfirmed());
    }

    private function createConfirmedUser(string $email): User
    {
        $user = $this->userFactory->create(
            $email,
            $this->faker->name(),
            $this->faker->password(),
            $this->uuidTransformer->transformFromString($this->faker->uuid())
        );
        $user->setConfirmed(true);

        return $user;
    }

    private function updateEmail(User $user, string $email): DomainEventCollection
    {
        $password = $this->faker->password();

        return $user->update(
            new UserUpdate($email, $this->faker->name(), $password, $password),
            $this->faker->sha256(),
            $this->faker->uuid(),
            $this->userUpdateEventFactory
        );
    }
}
