<?php

declare(strict_types=1);

namespace App\User\Application\CommandHandler;

use App\Shared\Domain\Bus\Command\CommandHandlerInterface;
use App\User\Application\Command\UploadUserAvatarCommand;
use App\User\Application\Factory\AvatarKeyFactoryInterface;
use App\User\Domain\Contract\AvatarImageNormalizerInterface;
use App\User\Domain\Contract\AvatarStorageInterface;
use App\User\Domain\Contract\AvatarUrlResolverInterface;
use App\User\Domain\Repository\UserRepositoryInterface;

final readonly class UploadUserAvatarCommandHandler implements CommandHandlerInterface
{
    private const CONTENT_TYPE = 'image/webp';

    public function __construct(
        private AvatarImageNormalizerInterface $imageNormalizer,
        private AvatarKeyFactoryInterface $keyFactory,
        private AvatarStorageInterface $storage,
        private AvatarUrlResolverInterface $urlResolver,
        private UserRepositoryInterface $userRepository,
    ) {
    }

    public function __invoke(UploadUserAvatarCommand $command): void
    {
        $image = $this->imageNormalizer->normalize($command->contents);
        $key = $this->keyFactory->create();
        $this->storage->put($key, $image, self::CONTENT_TYPE);

        $user = $command->user;
        $previousKey = $user->changeAvatar($key, $this->urlResolver->resolve($key));

        try {
            $this->userRepository->save($user);
        } catch (\Throwable $error) {
            $this->storage->delete($key);

            throw $error;
        }

        if ($previousKey !== null) {
            $this->storage->delete($previousKey);
        }
    }
}
