<?php

declare(strict_types=1);

namespace App\Tests\Integration\User\Application\CommandHandler;

use App\Tests\Integration\User\UserIntegrationTestCase;
use App\User\Application\Command\RemoveUserAvatarCommand;
use App\User\Application\Command\UploadUserAvatarCommand;
use App\User\Application\CommandHandler\RemoveUserAvatarCommandHandler;
use App\User\Application\CommandHandler\UploadUserAvatarCommandHandler;
use App\User\Domain\Contract\AvatarStorageInterface;
use App\User\Domain\Entity\UserInterface;
use App\User\Domain\Exception\InvalidAvatarException;

final class UserAvatarCommandHandlersIntegrationTest extends UserIntegrationTestCase
{
    private const FIXTURES = __DIR__ . '/../../../../Fixtures/Avatar/';

    private UploadUserAvatarCommandHandler $uploadHandler;
    private RemoveUserAvatarCommandHandler $removeHandler;
    private AvatarStorageInterface $storage;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();
        $this->uploadHandler = $this->container->get(UploadUserAvatarCommandHandler::class);
        $this->removeHandler = $this->container->get(RemoveUserAvatarCommandHandler::class);
        $this->storage = $this->container->get(AvatarStorageInterface::class);
    }

    public function testUploadPersistsTheKeyAndTheUrlIsDerivedWhenTheUserIsLoaded(): void
    {
        $user = $this->createPersistedUserWithEmail($this->faker->unique()->email());

        ($this->uploadHandler)(new UploadUserAvatarCommand($user, $this->fixture('photo.png')));
        $this->clearUserDocumentState();

        $reloaded = $this->reload($user);
        $key = $reloaded->getAvatarKey();
        $this->assertNotNull($key);
        $this->assertNotNull($this->storage->get($key));
        $this->assertStringEndsWith('/' . $key, (string) $reloaded->getAvatarUrl());
    }

    public function testReplacingDeletesThePreviousObject(): void
    {
        $user = $this->createPersistedUserWithEmail($this->faker->unique()->email());
        ($this->uploadHandler)(new UploadUserAvatarCommand($user, $this->fixture('photo.png')));
        $firstKey = (string) $user->getAvatarKey();

        ($this->uploadHandler)(new UploadUserAvatarCommand($user, $this->fixture('photo.webp')));

        $this->assertNull($this->storage->get($firstKey));
        $this->assertNotSame($firstKey, $user->getAvatarKey());
        $this->assertNotNull($this->storage->get((string) $user->getAvatarKey()));
    }

    public function testRemoveClearsTheKeyAndDeletesTheObject(): void
    {
        $user = $this->createPersistedUserWithEmail($this->faker->unique()->email());
        ($this->uploadHandler)(new UploadUserAvatarCommand($user, $this->fixture('photo.png')));
        $key = (string) $user->getAvatarKey();

        ($this->removeHandler)(new RemoveUserAvatarCommand($user));
        $this->clearUserDocumentState();

        $reloaded = $this->reload($user);
        $this->assertNull($reloaded->getAvatarKey());
        $this->assertNull($reloaded->getAvatarUrl());
        $this->assertNull($this->storage->get($key));
    }

    public function testRejectedImageLeavesTheUserWithoutAvatar(): void
    {
        $user = $this->createPersistedUserWithEmail($this->faker->unique()->email());

        try {
            ($this->uploadHandler)(
                new UploadUserAvatarCommand($user, $this->fixture('not-an-image.txt'))
            );
            $this->fail('Expected InvalidAvatarException was not thrown');
        } catch (InvalidAvatarException $exception) {
            $this->assertNotSame('', $exception->getMessage());
        }

        $this->clearUserDocumentState();
        $this->assertNull($this->reload($user)->getAvatarKey());
    }

    private function reload(UserInterface $user): UserInterface
    {
        $reloaded = $this->userRepository()->findById($user->getId());
        $this->assertNotNull($reloaded);

        return $reloaded;
    }

    private function fixture(string $name): string
    {
        return (string) file_get_contents(self::FIXTURES . $name);
    }
}
