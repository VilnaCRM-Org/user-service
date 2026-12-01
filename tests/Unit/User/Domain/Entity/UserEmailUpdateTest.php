<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Domain\Entity;

use App\Shared\Domain\Collection\DomainEventCollection;
use App\User\Domain\Entity\User;
use App\User\Domain\Event\EmailChangeRequestedEvent;
use App\User\Domain\ValueObject\UserUpdate;

final class UserEmailUpdateTest extends UserTestCase
{
    public function testCaseOnlyEmailResubmissionIsTreatedAsUnchanged(): void
    {
        $user = $this->createConfirmedUser('Own.User@Example.com');
        $this->userUpdateEventFactory->expects($this->never())
            ->method('createEmailChangeRequested');

        $events = $this->updateEmail($user, '  own.user@EXAMPLE.com ');

        $this->assertCount(0, $events);
        $this->assertSame('Own.User@Example.com', $user->getEmail());
        $this->assertSame('own.user@example.com', $user->getNormalizedEmail());
        $this->assertTrue($user->isConfirmed());
    }

    public function testRealEmailChangeOnlyRequestsTheSwitch(): void
    {
        $user = $this->createConfirmedUser($this->faker->unique()->safeEmail());
        $newEmail = 'completely.different@example.org';
        $this->userUpdateEventFactory->method('createEmailChangeRequested')
            ->willReturn(new EmailChangeRequestedEvent(
                (string) $user->getId(),
                $user->getEmail(),
                $newEmail,
                $this->faker->uuid()
            ));
        $currentEmail = $user->getEmail();

        $events = $this->updateEmail($user, $newEmail);

        $this->assertCount(1, $events);
        $this->assertSame($currentEmail, $user->getEmail());
        $this->assertSame($newEmail, $user->getPendingEmail());
        $this->assertTrue($user->isConfirmed());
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
            null,
            $this->faker->uuid(),
            $this->userUpdateEventFactory
        );
    }
}
